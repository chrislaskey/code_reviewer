defmodule Core.NotificationsTest do
  use Core.BackendCase, async: false

  alias Core.Helpers.{Ids, Time}
  alias Core.Notifications

  defp limit(name, kinds, per, when_reached) do
    %{
      "name" => name,
      "kinds" => kinds,
      "per" => per,
      "max" => 2,
      "window_minutes" => 60,
      "when_reached" => when_reached
    }
  end

  defp notification(kind, recipient, actor_id \\ nil) do
    %{"kind" => kind, "channel" => "email", "recipient" => recipient, "actor_id" => actor_id, "subject_id" => nil}
  end

  test "notifications_refuse_or_suppress_past_a_limit_and_log_them" do
    limits = [
      limit("codes", ["sign_in_code"], "recipient", "refuse"),
      limit("from_others", ["invite"], "recipient", "suppress")
    ]

    alice = Ids.new()
    invite = notification("invite", " Bob@Example.com ", alice)
    assert {:ok, %{"sent" => true}} = Notifications.create(invite, limits)
    assert {:ok, %{"sent" => true}} = Notifications.create(invite, limits)
    assert {:ok, %{"sent" => false}} = Notifications.create(invite, limits), "suppressed"

    code = notification("sign_in_code", "bob@example.com")
    assert {:ok, %{"sent" => true}} = Notifications.create(code, limits)
    assert {:ok, %{"sent" => true}} = Notifications.create(code, limits)
    assert {:error, :limit_reached} = Notifications.create(code, limits)
    assert {:ok, %{"sent" => true}} = Notifications.create(notification("sign_in_code", "carol@example.com"), limits)

    %{rows: rows} =
      Core.Repo.query!("SELECT outcome FROM app_notifications WHERE recipient = 'bob@example.com' AND kind = 'invite'")

    assert Enum.sort(List.flatten(rows)) == ["sent", "sent", "suppressed"]
  end

  test "notifications_count_per_actor_and_per_server" do
    alice = Ids.new()
    per_actor = [limit("per_actor", [], "actor", "refuse")]
    assert {:ok, _} = Notifications.create(notification("password_changed", "a@example.com"), per_actor)
    assert {:ok, _} = Notifications.create(notification("password_changed", "b@example.com", alice), per_actor)
    assert {:ok, _} = Notifications.create(notification("password_changed", "c@example.com", alice), per_actor)

    assert {:error, :limit_reached} =
             Notifications.create(notification("password_changed", "d@example.com", alice), per_actor)

    per_server = [limit("per_server", [], "server", "refuse")]
    assert {:error, :limit_reached} = Notifications.create(notification("invite", "e@example.com"), per_server)
  end

  test "notifications_delete_old_keeps_ninety_days" do
    {:ok, _} = Notifications.create(notification("invite", "bob@example.com"))
    assert {:ok, 0} = Notifications.delete_old(Time.now())
    assert {:ok, 1} = Notifications.delete_old(DateTime.add(Time.now(), 91, :day))
  end
end
