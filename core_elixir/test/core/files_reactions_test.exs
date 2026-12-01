defmodule Core.FilesReactionsTest do
  use Core.BackendCase, async: false

  import Ecto.Query
  alias Core.App.{FilesReactions, Memberships}
  alias Core.Data.AppCommunities
  alias Core.Helpers.Ids
  alias Core.Repo
  alias Core.Sync

  # Alice's community, open to Bob, who joined, with her file in it
  defp garden do
    alice = signed_up("alice@example.com")["user"]["id"]
    bob = signed_up("bob@example.com")["user"]["id"]
    community = personal_community(alice)
    Repo.update_all(from(c in AppCommunities, where: c.id == ^community), set: [join_policy: "open"])
    {:ok, _} = Memberships.create(bob, community)
    file_id = Ids.new()
    {:ok, %{"events" => [%{"status" => "applied"}]}} = Sync.push(alice, [file_create(file_id, community, "a.txt")], [])
    %{alice: alice, bob: bob, community: community, file_id: file_id}
  end

  defp counts(actor_id, file_id) do
    {:ok, %{"rows" => rows}} = FilesReactions.list(actor_id, file_id)
    rows |> Enum.map(&(&1["reaction"]["emoji"] || &1["reaction"]["reaction_file_id"])) |> Enum.frequencies()
  end

  defp settings(community, settings),
    do: Repo.update_all(from(c in AppCommunities, where: c.id == ^community), set: [settings: settings])

  test "a reaction is given, given again on the same row, taken back, and refused unless allowed" do
    %{alice: alice, bob: bob, community: community, file_id: file_id} = garden()

    {:ok, fire} = FilesReactions.create(bob, file_id, community, %{"emoji" => "🔥"})
    {:ok, again} = FilesReactions.create(bob, file_id, community, %{"emoji" => "🔥"})
    assert again["id"] == fire["id"]
    {:ok, _} = FilesReactions.create(alice, file_id, community, %{"emoji" => "🔥"})
    assert counts(alice, file_id) == %{"🔥" => 2}

    assert FilesReactions.create(bob, file_id, community, %{"emoji" => "🔥🔥"}) == {:error, {:refused, "not_one_emoji"}}
    assert FilesReactions.create(bob, file_id, community, %{"emoji" => "a"}) == {:error, {:refused, "not_one_emoji"}}
    sticker = Ids.new()

    assert FilesReactions.create(bob, file_id, community, %{"file" => sticker}) ==
             {:error, {:refused, "reaction_not_allowed"}}

    settings(community, %{"reactions_emojis" => ["❤️"], "reactions_file_ids" => [sticker]})
    {:ok, given} = FilesReactions.create(bob, file_id, community, %{"file" => sticker})
    assert given["reaction_file_id"] == sticker

    assert FilesReactions.create(bob, file_id, community, %{"emoji" => "😂"}) ==
             {:error, {:refused, "reaction_not_allowed"}}

    assert FilesReactions.delete(alice, fire["id"]) == :ok, "an admin takes back anyone's"
    assert counts(bob, file_id) == %{"🔥" => 1, sticker => 1}
    {:ok, revived} = FilesReactions.create(bob, file_id, community, %{"emoji" => "❤️"})
    assert FilesReactions.delete(bob, revived["id"]) == :ok
    {:ok, revived_again} = FilesReactions.create(bob, file_id, community, %{"emoji" => "❤️"})
    assert revived_again["id"] == revived["id"], "the same row, revived"
  end

  test "a member's reactions leave with the membership, come back with a rejoin, and sync" do
    %{alice: alice, bob: bob, community: community, file_id: file_id} = garden()
    {_rows, cursor} = pull_all(alice, nil)
    {:ok, fire} = FilesReactions.create(bob, file_id, community, %{"emoji" => "🔥"})

    {rows, _cursor} = pull_all(alice, cursor)
    assert fire["id"] in ids_of(rows, "app_files_reactions")

    {:ok, _} = Memberships.delete(bob, community)
    assert counts(alice, file_id) == %{}
    {:ok, _} = Memberships.create(bob, community)
    assert counts(alice, file_id) == %{"🔥" => 1}
  end

  test "a pushed reaction is applied and answered, and refused outside the community" do
    %{bob: bob, community: community, file_id: file_id} = garden()
    carol = signed_up("carol@example.com")["user"]["id"]

    event =
      Core.Sync.Events.create("app_files_reactions", Ids.new(), %{
        "file_id" => file_id,
        "community_id" => community,
        "emoji" => "🙌"
      })

    {:ok, %{"events" => [%{"status" => "applied"} = answer]}} = Sync.push(bob, [event], [])
    assert answer["server"]["row"]["emoji"] == "🙌"
    # A retry is answered again
    {:ok, %{"events" => [%{"status" => "applied"}]}} = Sync.push(bob, [event], [])

    other = %{event | "id" => Ids.new(), "row_id" => Ids.new()}
    {:ok, %{"events" => [refused]}} = Sync.push(carol, [other], [])
    assert refused["reason"] == "not_a_member"
  end
end
