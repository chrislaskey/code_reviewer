defmodule Core.Data.AppFilesReactions do
  @moduledoc """
  File reaction records: the `app_files_reactions` schema and its reads
  and writes, see `docs/design/reactions.md`. A person's reaction to a
  file in a community, an emoji or a file given as the reaction,
  `reaction_file_id`. Only `Core.App.FilesReactions` writes them.
  """
  use Ecto.Schema
  import Core.Data.SyncedRow, only: [sync_columns: 0]
  import Ecto.Query
  alias Core.Data.SyncedRow
  alias Core.Repo

  @table "app_files_reactions"
  @primary_key {:id, Ecto.UUID, autogenerate: false}
  schema @table do
    field :file_id, Ecto.UUID
    field :community_id, Ecto.UUID
    field :user_id, Ecto.UUID
    field :users_communities_id, Ecto.UUID
    field :emoji, :string
    field :reaction_file_id, Ecto.UUID
    sync_columns()
  end

  def table, do: @table

  @doc "The row as the wire carries it."
  def to_wire(row) do
    Map.merge(SyncedRow.wire(row), %{
      "file_id" => row.file_id,
      "community_id" => row.community_id,
      "user_id" => row.user_id,
      "users_communities_id" => row.users_communities_id,
      "emoji" => row.emoji,
      "reaction_file_id" => row.reaction_file_id
    })
  end

  @doc "Gets a row by id, deleted or not."
  def get(id), do: Repo.get(__MODULE__, id)

  @doc "The person's row for the same reaction to the file in the community, deleted or not: one at most."
  def get_same(row) do
    Repo.one(
      from r in __MODULE__,
        where: r.file_id == ^row.file_id and r.community_id == ^row.community_id and r.user_id == ^row.user_id,
        where: ^same_reaction(row)
    )
  end

  @doc """
  The live rows of the file the user sees, newest first: in a community
  they are a live member of, while the file is in it.
  """
  def list_live_of_file_visible_to(user_id, file_id) do
    Repo.all(
      from r in __MODULE__,
        where: r.file_id == ^file_id and is_nil(r.deleted_at),
        where: ^member_of_community(user_id),
        where:
          fragment(
            "EXISTS (SELECT 1 FROM app_files_communities WHERE file_id = ? AND community_id = ? AND deleted_at IS NULL)",
            r.file_id,
            r.community_id
          ),
        order_by: [desc: r.inserted_at, desc: r.id]
    )
  end

  @doc "The live rows given under the membership."
  def list_live_of_membership(membership_id),
    do: Repo.all(from r in __MODULE__, where: r.users_communities_id == ^membership_id and is_nil(r.deleted_at))

  @doc "The rows under the membership deleted at the moment it was: what left the community with the member."
  def list_of_membership_deleted_at(membership_id, deleted_at),
    do: Repo.all(from r in __MODULE__, where: r.users_communities_id == ^membership_id and r.deleted_at == ^deleted_at)

  @doc "Inserts a new row, or writes over its stored one, and publishes it."
  def write(row), do: SyncedRow.write(row, @table)

  @doc "The rows the user sees with a version in the range: their own, and those of their communities."
  def list_synced_after(user_id, after_version, through, limit) do
    Repo.all(
      from r in __MODULE__,
        where: r.global_sync_version > ^after_version and r.global_sync_version <= ^through,
        where: ^visible_to(user_id),
        order_by: r.global_sync_version,
        limit: ^limit
    )
  end

  @doc "The live rows of the community with a version in the range, for a backfill."
  def list_live_of_community_after(community_id, after_version, through, limit) do
    Repo.all(
      from r in __MODULE__,
        where: r.community_id == ^community_id and is_nil(r.deleted_at),
        where: r.global_sync_version > ^after_version and r.global_sync_version <= ^through,
        order_by: r.global_sync_version,
        limit: ^limit
    )
  end

  # The same emoji, or the same file given, whichever the row has
  defp same_reaction(%{emoji: nil, reaction_file_id: file_id}),
    do: dynamic([r], is_nil(r.emoji) and r.reaction_file_id == ^file_id)

  defp same_reaction(%{emoji: emoji}), do: dynamic([r], r.emoji == ^emoji and is_nil(r.reaction_file_id))

  # The user's own rows, and every row of a community they are a live member of
  defp visible_to(user_id), do: dynamic([r], r.user_id == type(^user_id, Ecto.UUID) or ^member_of_community(user_id))

  # A row of a community the user is a live member of
  defp member_of_community(user_id) do
    dynamic(
      [r],
      fragment(
        "? IN (SELECT community_id FROM app_users_communities WHERE user_id = ? AND deleted_at IS NULL)",
        r.community_id,
        type(^user_id, Ecto.UUID)
      )
    )
  end
end
