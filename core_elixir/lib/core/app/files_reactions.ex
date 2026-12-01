defmodule Core.App.FilesReactions do
  @moduledoc """
  A person's reactions to a file, as `files_reactions` does in Rust, see
  `docs/design/reactions.md`: what a pushed `app_files_reactions` event
  and Axum's routes do. Plain Ecto writes, each recorded as the actor's
  event. A live member reacts in a community the file is in, with what
  the community allows. Giving the same reaction again revives its row;
  taking it back soft-deletes it. A reaction goes with its membership.

  Rust keeps a reaction's emoji as it is kept before it makes the event,
  so this checks only that it is one grapheme with an emoji in it.
  """
  alias Core.Data.{AppCommunities, AppEvents, AppFilesCommunities, AppFilesReactions, AppSyncVersions, AppUsers}
  alias Core.Data.{AppUsersCommunities, SyncedRow}
  alias Core.Helpers.{Ids, Time}
  alias Core.Permissions
  alias Core.Repo
  alias Core.Sync.{Answers, Events, Merge}

  @create_fields ~w(file_id community_id emoji reaction_file_id)
  @update_fields ~w(deleted_at)
  @emoji ~r/\p{Extended_Pictographic}|\p{Regional_Indicator}/u

  @doc """
  Applies a pushed event of the actor's to a reaction and answers it, or
  `{:error, :trial_writes_full}` for a trial past its writes, which ends
  the push.
  """
  def apply_event(actor_id, %{"id" => id} = event) do
    case AppEvents.get(id) do
      nil ->
        Repo.transaction(fn ->
          AppSyncVersions.lock()
          answer = decide(actor_id, event)
          if answer["status"] == "applied", do: Events.record(actor_id, event, answer)
          answer
        end)
        |> case do
          {:ok, answer} -> answer
          {:error, reason} -> {:error, reason}
        end

      recorded ->
        Answers.from_record(recorded, server_row(AppFilesReactions.get(recorded.row_id)))
    end
  end

  defp decide(actor_id, %{"type" => "create", "id" => id, "row_id" => row_id, "changes" => changes} = event) do
    file_id = changes["file_id"]
    community_id = changes["community_id"]
    membership = if uuid?(community_id), do: AppUsersCommunities.get_live(actor_id, community_id)

    cond do
      reason = Merge.not_editable(changes, @create_fields) ->
        Answers.rejected(id, reason)

      is_nil(membership) ->
        Answers.rejected(id, "not_a_member")

      not (uuid?(file_id) and in_community?(file_id, community_id)) ->
        Answers.rejected(id, "unknown_file")

      reason = refusal_of_reaction(changes["emoji"], changes["reaction_file_id"]) ->
        Answers.rejected(id, reason)

      not allowed?(AppCommunities.get(community_id), changes["emoji"], changes["reaction_file_id"]) ->
        Answers.rejected(id, "reaction_not_allowed")

      true ->
        now = Time.now()

        new = %AppFilesReactions{
          id: row_id,
          file_id: file_id,
          community_id: community_id,
          user_id: actor_id,
          users_communities_id: membership.id,
          emoji: changes["emoji"],
          reaction_file_id: changes["reaction_file_id"],
          inserted_at: made_at(event, now),
          updated_at: now,
          version: 1
        }

        case AppFilesReactions.get_same(new) do
          %AppFilesReactions{deleted_at: nil} = existing ->
            applied(id, existing)

          nil ->
            if AppFilesReactions.get(row_id),
              do: Answers.rejected(id, "exists"),
              else: applied(id, AppFilesReactions.write(new))

          taken_back ->
            applied(id, give_again(taken_back, membership, now))
        end
    end
  end

  defp decide(actor_id, %{"type" => "update", "id" => id, "row_id" => row_id, "changes" => changes}) do
    row = AppFilesReactions.get(row_id)

    cond do
      reason = Merge.not_editable(changes, @update_fields) ->
        Answers.rejected(id, reason, server_row(row))

      is_nil(row) ->
        Answers.rejected(id, "unknown_row")

      true ->
        case {row.deleted_at, Time.from_wire(Map.get(changes, "deleted_at", Time.to_wire(row.deleted_at)))} do
          {_, :error} -> Answers.rejected(id, "invalid: deleted_at", server_row(row))
          {%DateTime{}, {:ok, nil}} -> give_again_by(actor_id, id, row)
          {nil, {:ok, %DateTime{} = at}} -> take_back_by(actor_id, id, row, at)
          _ -> applied(id, row)
        end
    end
  end

  defp decide(_actor_id, %{"id" => id}), do: Answers.rejected(id, "invalid: type")

  defp give_again_by(actor_id, id, row) do
    membership = AppUsersCommunities.get_live(actor_id, row.community_id)

    cond do
      row.user_id != actor_id -> Answers.rejected(id, "not_owner", server_row(row))
      is_nil(membership) -> Answers.rejected(id, "not_a_member", server_row(row))
      not in_community?(row.file_id, row.community_id) -> Answers.rejected(id, "unknown_file", server_row(row))
      true -> applied(id, give_again(row, membership, Time.now()))
    end
  end

  defp take_back_by(actor_id, id, row, at) do
    own = row.user_id == actor_id
    permission = if own, do: "app:files_reactions:delete", else: "app:files_reactions:delete:community"

    if Permissions.enabled?(Permissions.in_community(actor_id, row.community_id), permission) do
      taken_back = %{SyncedRow.changed(row, Time.now()) | deleted_at: at, deleted_by_id: actor_id}
      applied(id, AppFilesReactions.write(taken_back))
    else
      Answers.rejected(id, if(own, do: "permission_missing", else: "not_owner"), server_row(row))
    end
  end

  defp give_again(row, membership, now) do
    AppFilesReactions.write(%{
      SyncedRow.changed(row, now)
      | users_communities_id: membership.id,
        deleted_at: nil,
        deleted_by_id: nil
    })
  end

  @doc "Why the reaction is refused, if it is: exactly one of an emoji, one grapheme, or a file."
  def refusal_of_reaction(emoji, reaction_file_id) do
    cond do
      is_nil(emoji) == is_nil(reaction_file_id) -> "emoji_or_file"
      is_nil(emoji) -> if uuid?(reaction_file_id), do: nil, else: "emoji_or_file"
      is_binary(emoji) and String.length(emoji) == 1 and Regex.match?(@emoji, emoji) -> nil
      true -> "not_one_emoji"
    end
  end

  # The community's settings: every emoji unless they list some, and the files they list
  defp allowed?(%AppCommunities{settings: settings}, emoji, nil) do
    case settings["reactions_emojis"] do
      nil -> true
      listed -> emoji in listed
    end
  end

  defp allowed?(%AppCommunities{settings: settings}, nil, reaction_file_id),
    do: reaction_file_id in (settings["reactions_file_ids"] || [])

  defp allowed?(_community, _emoji, _reaction_file_id), do: false

  defp in_community?(file_id, community_id) do
    match?(%AppFilesCommunities{deleted_at: nil}, AppFilesCommunities.get_by_file_and_community(file_id, community_id))
  end

  defp made_at(%{"made_at" => made_at}, now) do
    case Time.from_wire(made_at) do
      {:ok, %DateTime{} = at} -> at
      _ -> now
    end
  end

  defp made_at(_event, now), do: now

  defp applied(id, row), do: Answers.applied(id, row.version, %{}, server_row(row))

  @doc "The reaction as a row on the wire, or nil."
  def server_row(nil), do: nil
  def server_row(row), do: Answers.table_row(AppFilesReactions.table(), AppFilesReactions.to_wire(row))

  @doc "Deletes the member's live reactions with their membership, at its moment, in the caller's transaction."
  def delete_with_membership(membership) do
    for row <- AppFilesReactions.list_live_of_membership(membership.id) do
      AppFilesReactions.write(%{
        SyncedRow.changed(row, Time.now())
        | deleted_at: membership.deleted_at,
          deleted_by_id: membership.deleted_by_id
      })
    end

    :ok
  end

  @doc "Revives the reactions that left with the membership at `left_at`, in the caller's transaction."
  def revive_with_membership(membership, left_at) do
    for row <- AppFilesReactions.list_of_membership_deleted_at(membership.id, left_at) do
      AppFilesReactions.write(%{SyncedRow.changed(row, Time.now()) | deleted_at: nil, deleted_by_id: nil})
    end

    :ok
  end

  # Axum's routes

  @doc """
  The file's reactions the actor sees, newest first, each with who gave
  it; Rust counts them.
  """
  def list(actor_id, file_id) do
    rows = AppFilesReactions.list_live_of_file_visible_to(actor_id, file_id)

    {:ok,
     %{
       "rows" =>
         Enum.map(rows, fn row ->
           user = AppUsers.get(row.user_id)
           %{"reaction" => AppFilesReactions.to_wire(row), "user" => user && AppUsers.to_wire(user)}
         end)
     }}
  end

  @doc "Gives the actor's reaction, `%{\"emoji\" => …}` or `%{\"file\" => …}`, to the file in the community."
  def create(actor_id, file_id, community_id, reaction) do
    event =
      Events.create(AppFilesReactions.table(), Ids.new(), %{
        "file_id" => file_id,
        "community_id" => community_id,
        "emoji" => reaction["emoji"],
        "reaction_file_id" => reaction["file"]
      })

    result(apply_event(actor_id, event))
  end

  @doc "Takes the reaction back: the actor's own, or anyone's as an admin of its community."
  def delete(actor_id, id) do
    case AppFilesReactions.get(id) do
      %AppFilesReactions{deleted_at: nil} = row ->
        event =
          Events.update(AppFilesReactions.table(), row.id, row.version, %{"deleted_at" => nil}, %{
            "deleted_at" => Time.to_wire(Time.now())
          })

        with {:ok, _row} <- result(apply_event(actor_id, event)), do: :ok

      _ ->
        {:error, :not_found}
    end
  end

  defp result({:error, reason}), do: {:error, reason}
  defp result(%{"status" => "applied", "server" => %{"row" => row}}), do: {:ok, row}
  defp result(%{"reason" => "not_a_member"}), do: {:error, :not_a_member}
  defp result(%{"reason" => "permission_missing"}), do: {:error, :permission_missing}
  defp result(%{"reason" => reason}) when reason in ["unknown_file", "unknown_row"], do: {:error, :not_found}
  defp result(%{"reason" => reason}), do: {:error, {:refused, reason}}

  defp uuid?(value), do: is_binary(value) and match?({:ok, _}, Ecto.UUID.cast(value))
end
