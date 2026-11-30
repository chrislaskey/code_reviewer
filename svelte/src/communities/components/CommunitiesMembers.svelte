<!-- A community's members, on its page: each with their role, and for an
     admin a button to give another role. A role changes on the server,
     which keeps the community's last admin one, so it needs a
     connection in the app. -->
<script>
  import { t } from "ttag";
  import { membershipsList, membershipsUpdate } from "../../lib/core/index.js";
  import { loaded } from "../../lib/loaded.svelte.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import { permits } from "../../lib/permitted_ids.js";
  import { currentConnection } from "../../lib/current_connection.svelte.js";
  import { Badge, Button, ErrorMessage, Heading, Panel, Text } from "../../lib/components/index.js";

  /** @type {{ communityId: string }} */
  let { communityId } = $props();

  const members = loaded(() => membershipsList(communityId), { reloadOnSync: true });
  let error = $state("");
  let busy = $state(false);

  /**
   * @param {string} id
   * @param {string} role
   */
  async function giveRole(id, role) {
    busy = true;
    try {
      await membershipsUpdate(id, role);
      error = "";
      await members.reload();
    } catch (problem) {
      error = errorMessageOf(problem);
    } finally {
      busy = false;
    }
  }
</script>

<section class="flex flex-col gap-3">
  <Heading>{t`Members`}</Heading>
  <ErrorMessage message={error || members.error} />
  {#each members.value?.rows ?? [] as { membership, user } (membership.id)}
    {@const isAdmin = membership.role === "admin"}
    <Panel layout="row" class="justify-between gap-4">
      <span class="flex items-center gap-2">
        <Text as="span">{user.name}</Text>
        <Badge tone={isAdmin ? "primary" : "ghost"}>{isAdmin ? t`Admin` : t`Member`}</Badge>
      </span>
      {#if permits(members.value?.permitted_ids, "update", membership.id)}
        <Button
          size="sm"
          variant="ghost"
          disabled={busy || !currentConnection.value.online}
          onclick={() => giveRole(membership.id, isAdmin ? "member" : "admin")}
        >
          {isAdmin ? t`Make member` : t`Make admin`}
        </Button>
      {/if}
    </Panel>
  {/each}
  {#if !currentConnection.value.online && members.value?.permitted_ids.update}
    <Text tone="muted">{t`Changing a role needs a connection.`}</Text>
  {/if}
</section>
