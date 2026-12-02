defmodule CoreWeb.FilesReactionsController do
  use CoreWeb, :controller
  alias Core.App.FilesReactions

  def list(conn, params) do
    with {:ok, listed} <- FilesReactions.list(params["actor_id"], params["file_id"]), do: json(conn, listed)
  end

  def create(conn, params) do
    with {:ok, row} <-
           FilesReactions.create(
             params["actor_id"],
             params["file_id"],
             params["community_id"],
             params["reaction"] || %{}
           ),
         do: json(conn, row)
  end

  def delete(conn, params) do
    with :ok <- FilesReactions.delete(params["actor_id"], params["id"]), do: json(conn, %{})
  end
end
