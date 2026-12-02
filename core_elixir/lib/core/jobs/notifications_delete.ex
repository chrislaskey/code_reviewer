defmodule Core.Jobs.NotificationsDelete do
  @moduledoc """
  The daily removal of the notifications log's old rows, as
  `NotificationsDelete` in the Rust core, see
  `Core.Notifications.delete_old/1`.
  """
  use Oban.Worker, queue: :maintenance, max_attempts: 3

  alias Core.Helpers.Time
  alias Core.Notifications

  @impl Oban.Worker
  def perform(_job) do
    {:ok, _} = Notifications.delete_old(Time.now())
    :ok
  end
end
