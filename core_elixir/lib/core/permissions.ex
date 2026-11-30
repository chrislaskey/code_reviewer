defmodule Core.Permissions do
  @moduledoc """
  Who may do what, as `permissions` in the Rust core: the roles of
  `core/permissions.toml` and the permissions each holds, read when this
  compiles. Nothing is implied: a role holds exactly what its line lists.
  See `docs/design/permissions.md`.
  """
  alias Core.Data.AppUsersCommunities

  @file_path Path.expand("../../../core/permissions.toml", __DIR__)
  @external_resource @file_path
  @roles @file_path |> File.read!() |> TomlElixir.decode!()
  @community_roles Map.new(@roles["community_roles"], fn {role, held} -> {role, MapSet.new(held)} end)
  @known (Map.values(@roles["community_roles"]) ++ Map.values(@roles["user_roles"]))
         |> List.flatten()
         |> MapSet.new()

  @doc "The permissions of the user's role in the community; none when they are not a live member."
  def in_community(user_id, community_id) do
    case AppUsersCommunities.get_live(user_id, community_id) do
      nil -> MapSet.new()
      membership -> of_community_role(membership.role)
    end
  end

  @doc "The permissions a community role gives; none for a role the file does not list."
  def of_community_role(role), do: Map.get(@community_roles, role, MapSet.new())

  @doc "Whether the access holds the permission. A permission the file does not list is a typo, and raises."
  def enabled?(access, permission) do
    unless MapSet.member?(@known, permission),
      do: raise(ArgumentError, "#{permission} is in no role of core/permissions.toml")

    MapSet.member?(access, permission)
  end
end
