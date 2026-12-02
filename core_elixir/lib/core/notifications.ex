defmodule Core.Notifications do
  @moduledoc """
  The log of every notification Rust sends, as `notifications` in the
  Rust core: Rust asks before it sends each email, and this writes it to
  `app_notifications` and checks the limits of `core/limits.toml`, which
  count the log. Past one, it is refused, or suppressed: logged, and not
  sent. See `docs/design/limits.md`.
  """
  alias Core.Helpers.{Ids, Time}
  alias Core.Limits
  alias Core.Repo

  @kept_for_days 90

  @doc """
  Logs the notification and checks its limits, as `notifications::create`
  does: `{:ok, %{"sent" => true | false}}`, or `{:error, :limit_reached}`.
  """
  def create(params, limits \\ Limits.notifications()) do
    notification = %{
      kind: params["kind"],
      channel: params["channel"] || "email",
      recipient: String.downcase(String.trim(params["recipient"] || "")),
      actor_id: params["actor_id"],
      subject_id: params["subject_id"]
    }

    now = Time.now()

    Repo.transaction(fn ->
      suppressed =
        Enum.reduce(limits, false, fn limit, suppressed ->
          if Limits.counts?(limit, notification.kind) and reached?(limit, notification, now) do
            case limit["when_reached"] do
              "refuse" -> Repo.rollback(:limit_reached)
              "suppress" -> true
            end
          else
            suppressed
          end
        end)

      insert(notification, if(suppressed, do: "suppressed", else: "sent"), now)
      %{"sent" => not suppressed}
    end)
  end

  @doc "Deletes the log's rows older than #{@kept_for_days} days before the time, as `notifications::delete_old` does; how many."
  def delete_old(now) do
    before = DateTime.add(now, -@kept_for_days, :day)
    %{num_rows: count} = Repo.query!("DELETE FROM app_notifications WHERE inserted_at < $1", [before])
    {:ok, count}
  end

  defp reached?(limit, notification, now) do
    since = DateTime.add(now, -limit["window_minutes"], :minute)
    kinds = limit["kinds"] || []

    count_query =
      "SELECT COUNT(*) FROM app_notifications WHERE outcome = 'sent' AND inserted_at > $1 " <>
        "AND ($2 OR kind = ANY($3))"

    counted =
      case {limit["per"], notification.actor_id} do
        {"recipient", _} -> {" AND recipient = $4", [notification.recipient]}
        {"actor", nil} -> :nobody
        {"actor", actor_id} -> {" AND actor_id = $4", [Ecto.UUID.dump!(actor_id)]}
        {"server", _} -> {"", []}
      end

    case counted do
      :nobody ->
        false

      {filter, key} ->
        %{rows: [[count]]} = Repo.query!(count_query <> filter, [since, kinds == [], kinds] ++ key)
        count >= limit["max"]
    end
  end

  defp insert(notification, outcome, now) do
    Repo.query!(
      """
      INSERT INTO app_notifications (id, kind, channel, recipient, actor_id, subject_id, outcome, inserted_at)
      VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
      """,
      [
        Ecto.UUID.dump!(Ids.new()),
        notification.kind,
        notification.channel,
        notification.recipient,
        notification.actor_id && Ecto.UUID.dump!(notification.actor_id),
        notification.subject_id && Ecto.UUID.dump!(notification.subject_id),
        outcome,
        now
      ]
    )
  end
end
