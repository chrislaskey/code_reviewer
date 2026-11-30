<!-- /ops/suspensions: the suspensions, newest first, of an address or of
     everyone, each live one with a form to end it. See
     docs/design/suspensions.md. -->
<script>
  import { Badge, Button, ErrorMessage, Heading, Input, Label, Link, Text, Textarea } from "../../lib/components/index.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import { opsSuspensionsEnd, opsSuspensionsList } from "../api.js";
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
          <span class="grow"></span>
          <Link size="sm" href={opsNotificationsIndexUrl(suspension.email)}>Notifications to them</Link>
        </div>
        <Text size="sm" tone="muted">
          Suspended {shown(suspension.inserted_at)}{suspension.created_by_id ? "" : " from the command line"}{suspension.ended_at
            ? `, ended ${shown(suspension.ended_at)}`
            : ""}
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
            <Button type="submit" disabled={ending === suspension.id}>End the suspension</Button>
          </form>
          <Text size="sm" tone="muted">Ending it brings back what they made, unless 90 days have passed.</Text>
        {/if}
      </li>
    {/each}
  </ul>
</OpsLayout>
