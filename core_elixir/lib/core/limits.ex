defmodule Core.Limits do
  @moduledoc """
  The notifications' limits of `core/limits.toml`, as `limits` in the
  Rust core, read when this compiles. See `docs/design/limits.md`.
  """

  @file_path Path.expand("../../../core/limits.toml", __DIR__)
  @external_resource @file_path
  @notifications (@file_path |> File.read!() |> TomlElixir.decode!())["notifications"]

  @doc "The notifications' limits, in the file's order: each a map with `name`, `kinds`, `per`, `max`, `window_minutes` and `when_reached`."
  def notifications, do: @notifications

  @doc "Whether the limit counts notifications of the kind: every kind when it lists none."
  def counts?(limit, kind) do
    case limit["kinds"] do
      nil -> true
      [] -> true
      kinds -> kind in kinds
    end
  end
end
