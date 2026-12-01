defmodule Core.App.Memberships do
  @moduledoc """
  Joining and leaving a community, as `memberships::create` and `delete`
  do: each published, and recorded as the actor's event. A trial user and
  anyone else are never in one community. Only an open community, or one
  with no member yet, is joined this way. The first live member is the
  community's admin; the last admin leaves only when no one else is
  left. A member's reactions leave and come back with the membership.
  Giving a membership another role is not in the sample.
  """
  alias Core.App.FilesReactions
  alias Core.Data.{AppCommunities, AppSyncVersions, AppUsersCommunities, SyncedRow, TrialUsers}
  alias Core.Permissions
  alias Core.Helpers.{Ids, Time}
  alias Core.Repo
  alias Core.Sync.{Answers, Events}

  @doc "Joins a community the actor sees, or revives a membership left before."
  def create(actor_id, community_id) do
    Repo.transaction(fn ->
      AppSyncVersions.lock()
      actor_id |> create_in(community_id) |> AppUsersCommunities.to_wire()
    end)
  end

  @doc """
  Joins the community in the caller's transaction, which it rolls back
  with `:not_found` for one the actor may not see, and `:join_not_open`
  for one taking members by invite or request.
  """
  def create_in(actor_id, community_id) do
    community =
      case AppCommunities.get(community_id) do
        %AppCommunities{deleted_at: nil} = community -> community
        _ -> Repo.rollback(:not_found)
      end

    if TrialUsers.join_is_walled_off?(actor_id, community_id), do: Repo.rollback(:not_found)

    case AppUsersCommunities.get_by_user_and_community(actor_id, community_id) do
      %AppUsersCommunities{deleted_at: nil} -> :ok
      _ -> if not may_join?(community), do: Repo.rollback(:join_not_open)
    end

    table = AppUsersCommunities.table()
    now = Time.now()

    case AppUsersCommunities.get_by_user_and_community(actor_id, community_id) do
      nil ->
        membership =
          AppUsersCommunities.create(%AppUsersCommunities{
            id: Ids.new(),
            user_id: actor_id,
            community_id: community_id,
            role: joining_role(community_id),
            inserted_at: now,
            updated_at: now,
            version: 1
          })

        changes = %{"user_id" => actor_id, "community_id" => community_id, "role" => membership.role}
        recorded(actor_id, Events.create(table, membership.id, changes), membership)

      %AppUsersCommunities{deleted_at: nil} = live ->
        live

      left ->
        base = %{"deleted_at" => Time.to_wire(left.deleted_at)}
        event = Events.update(table, left.id, left.version, base, %{"deleted_at" => nil})

        membership =
          AppUsersCommunities.update(%{
            SyncedRow.changed(left, now)
            | role: joining_role(community_id),
              deleted_at: nil,
              deleted_by_id: nil
          })

        FilesReactions.revive_with_membership(membership, left.deleted_at)
        recorded(actor_id, event, membership)
    end
  end

  @doc "Leaves a community: soft-deletes the actor's live membership of it."
  def delete(actor_id, community_id) do
    Repo.transaction(fn ->
      AppSyncVersions.lock()

      delete_in(actor_id, community_id)
      %{}
    end)
  end

  @doc """
  Leaves the community in the caller's transaction, which it rolls back
  with `:not_found` for one the actor is not in, `:permission_missing`
  without `app:memberships:delete`, and `:last_admin` for its last admin
  while others remain.
  """
  def delete_in(actor_id, community_id) do
    case AppUsersCommunities.get_live(actor_id, community_id) do
      nil ->
        Repo.rollback(:not_found)

      membership ->
        access = Permissions.in_community(actor_id, community_id)
        unless Permissions.enabled?(access, "app:memberships:delete"), do: Repo.rollback(:permission_missing)
        members = AppUsersCommunities.list_live_of_community(community_id)
        others_remain = Enum.any?(members, &(&1.id != membership.id))
        if others_remain and last_admin?(membership, members), do: Repo.rollback(:last_admin)

        now = Time.now()

        event =
          Events.update(AppUsersCommunities.table(), membership.id, membership.version, %{"deleted_at" => nil}, %{
            "deleted_at" => Time.to_wire(now)
          })

        left =
          AppUsersCommunities.update(%{SyncedRow.changed(membership, now) | deleted_at: now, deleted_by_id: actor_id})

        FilesReactions.delete_with_membership(left)
        recorded(actor_id, event, left)
    end
  end

  # The role of someone joining now: admin for the first live member
  defp joining_role(community_id) do
    case AppUsersCommunities.list_live_of_community(community_id) do
      [] -> AppUsersCommunities.role_admin()
      _ -> AppUsersCommunities.role_member()
    end
  end

  # An open community, or one with no live member yet, whose first member creates it
  defp may_join?(%AppCommunities{join_policy: "open"}), do: true
  defp may_join?(community), do: AppUsersCommunities.list_live_of_community(community.id) == []

  defp last_admin?(membership, members) do
    admin = AppUsersCommunities.role_admin()
    membership.role == admin and not Enum.any?(members, &(&1.id != membership.id and &1.role == admin))
  end

  defp recorded(actor_id, event, membership) do
    Events.record(actor_id, event, Answers.applied(event["id"], membership.version, %{}, nil))
    membership
  end
end
