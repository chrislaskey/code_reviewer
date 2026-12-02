defmodule CoreWeb.NotificationsController do
  use CoreWeb, :controller
  alias Core.Notifications

  def create(conn, params) do
    with {:ok, created} <- Notifications.create(params), do: json(conn, created)
  end
end
