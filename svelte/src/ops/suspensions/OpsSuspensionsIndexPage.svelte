<!-- /ops/suspensions: the suspensions, newest first, of an address or of
     everyone, each live one with a form to end it, and a button to delete
     its account and block its email. See docs/design/suspensions.md. -->
<script>
  import { Badge, Button, ErrorMessage, Heading, Input, Label, Link, Text, Textarea } from "../../lib/components/index.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import { opsSuspensionsDeleteAccountAndBlockEmail, opsSuspensionsEnd, opsSuspensionsList } from "../api.js";
  import OpsLayout from "../layouts/OpsLayout.svelte";
  import { opsNotificationsIndexUrl, opsSuspensionsNewUrl, queryValue } from "../routes.js";

  const email = queryValue("email");

  /** @type {import("../api.js").Suspension[] | null} */
  let suspensions = $state(null);
  let error = $state("");
  /** The notes typed to end each live suspension, by its id. */
  /** @type {Record<string, string>} */
  let endNotes = $state({});
  let ending = $state("");
  /** The id of the suspension whose delete is asked to be confirmed. */
  let confirmingDelete = $state("");
  let deleting = $state("");

  function load() {
    opsSuspensionsList(email).then(
      (answer) => {
        endNotes = Object.fromEntries(answer.map((suspension) => [suspension.id, ""]));
        suspensions = answer;
      },
      (problem) => (error = errorMessageOf(problem)),
    );
  }
  load();

  /** @param {import("../api.js").Suspension} suspension */
  async function end(suspension) {
    ending = suspension.id;
    error = "";
    try {
      await opsSuspensionsEnd({ email: suspension.email, notes: endNotes[suspension.id] });
      load();
    } catch (problem) {
      error = errorMessageOf(problem);
    } finally {
      ending = "";
    }
  }

  /** @param {import("../api.js").Suspension} suspension */
  async function deleteAndBlock(suspension) {
    deleting = suspension.id;
    error = "";
    try {
      await opsSuspensionsDeleteAccountAndBlockEmail(suspension.email);
      load();
    } catch (problem) {
      error = errorMessageOf(problem);
    } finally {
      deleting = "";
      confirmingDelete = "";
    }
  }

  /** @param {string} at */
  function shown(at) {
    return new Date(at).toLocaleString();
  }
</script>

<OpsLayout>
  <Heading level={1}>Suspensions</Heading>
  <div class="flex flex-wrap items-end gap-3">
    <form method="get" class="flex flex-wrap items-end gap-3">
      <Label text="Email">
        <Input name="email" type="email" value={email} placeholder="Every account" />
      </Label>
      <Button type="submit">Show</Button>
    </form>
    <span class="grow"></span>
    <Button variant="primary" href={opsSuspensionsNewUrl(email)}>Suspend an account</Button>
  </div>
  <ErrorMessage message={error} />
  {#if suspensions && suspensions.length === 0}
    <Text tone="muted">No suspensions.</Text>
  {/if}
  <ul class="flex flex-col gap-4">
    {#each suspensions ?? [] as suspension (suspension.id)}
      <li class="flex flex-col gap-2 border-b border-base-300 pb-4">
        <div class="flex flex-wrap items-center gap-2">
          <span class="font-semibold">{suspension.email}</span>
          <Badge tone={suspension.ended_at ? "ghost" : "warning"}>{suspension.ended_at ? "Ended" : "Live"}</Badge>
          <Badge>{suspension.reason}</Badge>
          {#if suspension.account_deleted_at && !suspension.ended_at}
            <Badge tone="primary">Email blocked</Badge>
          {/if}
          <span class="grow"></span>
          <Link size="sm" href={opsNotificationsIndexUrl(suspension.email)}>Notifications to them</Link>
        </div>
        <Text size="sm" tone="muted">
          Suspended {shown(suspension.inserted_at)}{suspension.created_by_id ? "" : " from the command line"}{suspension.ended_at
            ? `, ended ${shown(suspension.ended_at)}`
            : ""}{suspension.account_deleted_at ? `, account deleted ${shown(suspension.account_deleted_at)}` : ""}
        </Text>
        {#if suspension.notes}
          <Text size="sm">{suspension.notes}</Text>
        {/if}
        {#if suspension.end_notes}
          <Text size="sm">Ended: {suspension.end_notes}</Text>
        {/if}
        {#if !suspension.ended_at}
          <form
            class="flex flex-wrap items-end gap-3"
            onsubmit={(event) => {
              event.preventDefault();
              end(suspension);
            }}
          >
            <Label text="Why it ends" class="grow">
              <Textarea rows={1} bind:value={endNotes[suspension.id]} />
            </Label>
            <Button type="submit" disabled={ending === suspension.id}>
              {suspension.account_deleted_at ? "Unblock the email" : "End the suspension"}
            </Button>
          </form>
          {#if suspension.account_deleted_at}
            <Text size="sm" tone="muted">Ending it lets the email sign up again. The account stays deleted.</Text>
          {:else}
            <Text size="sm" tone="muted">Ending it brings back what they made, unless 90 days have passed.</Text>
            {#if confirmingDelete === suspension.id}
              <div class="flex flex-wrap items-center gap-3">
                <Text size="sm">
                  Delete the account for good and block the email, and any address of it with a +tag, until the suspension ends?
                </Text>
                <Button variant="danger" disabled={deleting === suspension.id} onclick={() => deleteAndBlock(suspension)}>
                  Delete and block
                </Button>
                <Button onclick={() => (confirmingDelete = "")}>Cancel</Button>
              </div>
            {:else}
              <div>
                <Button size="sm" onclick={() => (confirmingDelete = suspension.id)}>Delete the account and block the email</Button>
              </div>
            {/if}
          {/if}
        {/if}
      </li>
    {/each}
  </ul>
</OpsLayout>
