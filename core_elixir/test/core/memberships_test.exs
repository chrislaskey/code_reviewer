defmodule Core.MembershipsTest do
  use Core.BackendCase, async: false

  alias Core.App.Memberships
  alias Core.Data.AppUsersCommunities

  defp role_of(user_id, community_id), do: AppUsersCommunities.get_live(user_id, community_id).role

  test "the first member is the admin, the last admin stays while others remain, and a rejoin is a join" do
    alice = signed_up("alice@example.com")["user"]["id"]
    bob = signed_up("bob@example.com")["user"]["id"]
    community = open_community(personal_community(alice))
    assert role_of(alice, community) == "admin"
    {:ok, _} = Memberships.create(bob, community)
    assert role_of(bob, community) == "member"

    assert Memberships.delete(alice, community) == {:error, :last_admin}
    {:ok, _} = Memberships.delete(bob, community)
    {:ok, _} = Memberships.delete(alice, community)

    {:ok, _} = Memberships.create(bob, community)
    assert role_of(bob, community) == "admin", "the first live member again"
    {:ok, _} = Memberships.create(alice, community)
    assert role_of(alice, community) == "member", "never the role she left with"
  end
end
