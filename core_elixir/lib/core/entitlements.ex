defmodule Core.Entitlements do
  @moduledoc """
  What a person may do because of what they bought, as `entitlements` in
  the Rust core: the grants of `core/entitlements.toml` and the features
  and limits each gives, read when this compiles. A person holds the
  grant of their kind and the grants of their products: every feature
  any lists, and for each limit the highest. See
  `docs/design/entitlements.md`.
  """

  @file_path Path.expand("../../../core/entitlements.toml", __DIR__)
  @external_resource @file_path
  @grants (@file_path |> File.read!() |> TomlElixir.decode!())["grants"]
  @known @grants
         |> Map.values()
         |> Enum.flat_map(fn gives -> gives["features"] ++ Map.keys(gives["limits"]) end)
         |> MapSet.new()

  @doc "The entitlements of a user of the kind, `full`, `local` or `trial`, holding the products' grants, `single_user_subscription` and the rest."
  def of_grants(kind, grants), do: held_by_grants(@grants, kind, grants)

  @doc false
  def held_by_grants(file, kind, grants) do
    [kind_key(kind) | grants]
    |> Enum.flat_map(fn key -> List.wrap(file[key]) end)
    |> Enum.reduce(%{features: MapSet.new(), limits: %{}}, fn gives, held ->
      %{
        features: MapSet.union(held.features, MapSet.new(gives["features"])),
        limits: Map.merge(held.limits, gives["limits"], fn _limit, a, b -> max(a, b) end)
      }
    end)
  end

  @doc "Whether the entitlements hold the feature. A feature the file does not list is a typo, and raises."
  def enabled?(entitlements, feature) do
    known!(feature)
    MapSet.member?(entitlements.features, feature)
  end

  @doc "The entitlements' limit. A limit the file does not list is a typo, and raises."
  def limit(entitlements, limit) do
    known!(limit)
    Map.get(entitlements.limits, limit, 0)
  end

  defp known!(entitlement) do
    unless MapSet.member?(@known, entitlement),
      do: raise(ArgumentError, "#{entitlement} is in no grant of core/entitlements.toml")
  end

  defp kind_key("full"), do: "free"
  defp kind_key("local"), do: "local"
  defp kind_key("trial"), do: "trial"
end
