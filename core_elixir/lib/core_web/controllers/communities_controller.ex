defmodule CoreWeb.CommunitiesController do
  use CoreWeb, :controller
  alias Core.App.Communities

  def list(conn, params), do: json(conn, Communities.list(params["actor_id"], params["filter"] || %{}))

  def create(conn, params) do
    with {:ok, community} <- Communities.create(params["actor_id"], params), do: json(conn, community)
  end
end
