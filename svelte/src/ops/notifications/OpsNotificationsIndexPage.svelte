<!-- /ops/notifications: the notifications log, newest first, to an
     address or to everyone: what was sent or held back by a limit, and
     who caused it. A push names its person, having no address. See
     docs/design/limits.md and docs/design/notifications.md. -->
<script>
  import { Badge, Button, ErrorMessage, Heading, Input, Label, Link, Text } from "../../lib/components/index.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import { opsNotificationsList } from "../api.js";
  import OpsLayout from "../layouts/OpsLayout.svelte";
  import { opsSuspensionsIndexUrl, queryValue } from "../routes.js";

  const recipient = queryValue("recipient");

  /** @type {import("../api.js").Notification[] | null} */
  let notifications = $state(null);
  let error = $state("");

  opsNotificationsList(recipient).then(
    (answer) => (notifications = answer),
    (problem) => (error = errorMessageOf(problem)),
  );
</script>

<OpsLayout>
  <Heading level={1}>Notifications</Heading>
  <form method="get" class="flex flex-wrap items-end gap-3">
    <Label text="Recipient">
      <Input name="recipient" type="email" value={recipient} placeholder="Every address" />
    </Label>
    <Button type="submit">Show</Button>
  </form>
  <ErrorMessage message={error} />
  {#if notifications && notifications.length === 0}
    <Text tone="muted">No notifications.</Text>
  {/if}
  <ul class="flex flex-col gap-3">
    {#each notifications ?? [] as notification (notification.id)}
      <li class="flex flex-col gap-1 border-b border-base-300 pb-3">
        <div class="flex flex-wrap items-center gap-2">
          <span class="font-semibold">{notification.recipient ?? `user ${notification.user_id}`}</span>
          <Badge>{notification.kind}</Badge>
          {#if notification.outcome !== "sent"}
            <Badge tone="warning">{notification.outcome}</Badge>
          {/if}
          <span class="grow"></span>
          {#if notification.recipient}
            <Link size="sm" href={opsSuspensionsIndexUrl(notification.recipient)}>Suspensions</Link>
          {/if}
        </div>
        <Text size="sm" tone="muted">
          {new Date(notification.inserted_at).toLocaleString()} · {notification.channel} · {notification.actor_id
            ? `caused by user ${notification.actor_id}`
            : "asked for, nobody signed in"}
        </Text>
      </li>
    {/each}
  </ul>
</OpsLayout>
