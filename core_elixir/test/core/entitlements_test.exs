defmodule Core.EntitlementsTest do
  use ExUnit.Case, async: true

  alias Core.Entitlements

  @file_text """
  [grants.free]
  features = []
  limits = { "example:communities:max" = 3 }
  [grants.single_user_subscription]
  features = ["example:posts:scheduled", "example:tickets:priority"]
  limits = { "example:communities:max" = 50 }
  [grants.license]
  features = ["example:posts:scheduled"]
  limits = { "example:communities:max" = 2 }
  """

  test "a person holds the union of their kind and their grants, and the highest limit" do
    file = TomlElixir.decode!(@file_text)["grants"]

    free = Entitlements.held_by_grants(file, "full", [])
    assert free.features == MapSet.new()
    assert free.limits == %{"example:communities:max" => 3}

    licensed = Entitlements.held_by_grants(file, "full", ["license"])
    assert licensed.features == MapSet.new(["example:posts:scheduled"])
    assert licensed.limits == %{"example:communities:max" => 3}

    both = Entitlements.held_by_grants(file, "full", ["license", "single_user_subscription"])
    assert MapSet.size(both.features) == 2
    assert both.limits == %{"example:communities:max" => 50}
  end

  test "the file's grants are read, and a string it does not list raises" do
    assert Entitlements.of_grants("full", []) == %{features: MapSet.new(), limits: %{}}

    assert_raise ArgumentError, fn ->
      Entitlements.enabled?(Entitlements.of_grants("full", []), "example:posts:scheduled")
    end
  end
end
