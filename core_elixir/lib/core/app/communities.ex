defmodule Core.App.Communities do
  @moduledoc "Communities: the ones a user sees, and the personal one a sign-up starts with."
  alias Core.App.Memberships
  alias Core.Data.{AppCommunities, AppSyncVersions, AppUsersCommunities}
  alias Core.Helpers.{Ids, Time}
  alias Core.Repo
  alias Core.Sync.{Answers, Events}

  @personal_name "Personal"
  @max_name_length 80

  @doc "Every community the actor sees, by name, with their live membership or nil."
  def list(actor_id), do: with_memberships(actor_id, AppCommunities.list_live(actor_id))

  @doc """
  The communities the actor sees that pass the filter, as
  `communities::list` answers: `%{"total", "rows"}`, a page of them by
  name, see docs/design/search.md. The filter is `name`, contained in
  any case, `membership`, `"all"` or `"mine"`, `offset` and `limit`.
  """
  def list(actor_id, filter) do
    {total, communities} =
      AppCommunities.search(
        actor_id,
        filter["name"] || "",
        filter["membership"] == "mine",
        filter["offset"] || 0,
        filter["limit"] || 0
      )

    %{"total" => total, "rows" => with_memberships(actor_id, communities)}
  end

  defp with_memberships(actor_id, communities) do
    memberships = actor_id |> AppUsersCommunities.list_live_of_user() |> Map.new(&{&1.community_id, &1})

    for community <- communities do
      membership = memberships[community.id]

      %{
        "community" => AppCommunities.to_wire(community),
        "membership" => membership && AppUsersCommunities.to_wire(membership)
      }
    end
  end

  @doc """
  Creates a community with the name, visibility and join policy given,
  which the actor joins as its admin, as `communities::create` does.
  `{:invalid, fields}` for a blank or long name, or a visibility and
  join policy nobody joins by.
  """
  def create(actor_id, params) do
    with {:ok, name} <- checked_name(params["name"]),
         :ok <- check_visibility_and_join_policy(params["visibility"], params["join_policy"]) do
      Repo.transaction(fn ->
        AppSyncVersions.lock()
        actor_id |> create_in(name, params["visibility"], params["join_policy"]) |> AppCommunities.to_wire()
      end)
    end
  end

  @doc """
  Creates a private community with the name, the one a person starts
  with, and the user's membership of it, each published and recorded as
  the user's event, as `communities::create_in` does. In the caller's
  transaction.
  """
  def create_in(user_id, name), do: create_in(user_id, name, "private", "invite")

  defp create_in(user_id, name, visibility, join_policy) do
    now = Time.now()

    community =
      AppCommunities.create(%AppCommunities{
        id: Ids.new(),
        name: name,
        visibility: visibility,
        join_policy: join_policy,
        inserted_at: now,
        updated_at: now,
        version: 1
      })

    changes = %{"name" => name, "visibility" => community.visibility, "join_policy" => community.join_policy}
    event = Events.create(AppCommunities.table(), community.id, changes)
    Events.record(user_id, event, Answers.applied(event["id"], community.version, %{}, nil))
    Memberships.create_in(user_id, community.id)
    community
  end

  defp checked_name(name) when is_binary(name) do
    name = String.trim(name)

    cond do
      name == "" ->
        {:error, {:invalid, %{"name" => ["is blank"]}}}

      String.length(name) > @max_name_length ->
        {:error, {:invalid, %{"name" => ["has #{@max_name_length} characters at most"]}}}

      true ->
        {:ok, name}
    end
  end

  defp checked_name(_name), do: {:error, {:invalid, %{"name" => ["is blank"]}}}

  # Public with open or request, private with invite, as `check_visibility_and_join_policy` allows
  defp check_visibility_and_join_policy("public", join_policy) when join_policy in ["open", "request"], do: :ok
  defp check_visibility_and_join_policy("private", "invite"), do: :ok

  defp check_visibility_and_join_policy("private", _),
    do: {:error, {:invalid, %{"join_policy" => ["is invite for a private community"]}}}

  defp check_visibility_and_join_policy("public", _),
    do: {:error, {:invalid, %{"join_policy" => ["is open or request for a public community"]}}}

  defp check_visibility_and_join_policy(_, _), do: {:error, {:invalid, %{"visibility" => ["is public or private"]}}}

  @doc "The name of the community a sign-up starts with."
  def personal_name, do: @personal_name
end
