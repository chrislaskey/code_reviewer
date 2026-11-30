<!-- /ops/suspensions/new: suspends an account, with why. See
     docs/design/suspensions.md. -->
<script>
  import { Alert, Button, ErrorMessage, Heading, Input, Label, Select, Textarea } from "../../lib/components/index.js";
  import { errorMessageOf } from "../../lib/error_message.js";
  import { SUSPENSION_REASONS, opsSuspensionsCreate } from "../api.js";
  import OpsLayout from "../layouts/OpsLayout.svelte";
  import { opsSuspensionsIndexUrl, queryValue } from "../routes.js";

  let email = $state(queryValue("email"));
  let reason = $state(SUSPENSION_REASONS[0]);
  let notes = $state("");
  let error = $state("");
  let busy = $state(false);

  /** @param {SubmitEvent} event */
  async function suspend(event) {
    event.preventDefault();
    busy = true;
    error = "";
    try {
      const suspension = await opsSuspensionsCreate({ email, reason, notes });
      window.location.assign(opsSuspensionsIndexUrl(suspension.email));
    } catch (problem) {
      error = errorMessageOf(problem);
      busy = false;
    }
  }
</script>

<OpsLayout>
  <Heading level={1}>Suspend an account</Heading>
  <Alert tone="warning">
    Everything they made leaves every community now: their posts, comments and memberships, and every community nobody else
    is in. Their invites expire, their join requests are cancelled, and they are signed out everywhere. Ending the suspension
    within 90 days brings their content back.
  </Alert>
  <form class="flex max-w-lg flex-col gap-4" onsubmit={suspend}>
    <Label text="Email">
      <Input type="email" required bind:value={email} />
    </Label>
    <Label text="Reason">
      <Select bind:value={reason}>
        {#each SUSPENSION_REASONS as choice (choice)}
          <option value={choice}>{choice}</option>
        {/each}
      </Select>
    </Label>
    <Label text="Notes">
      <Textarea rows={4} bind:value={notes} />
    </Label>
    <ErrorMessage message={error} />
    <div>
      <Button type="submit" variant="danger" disabled={busy}>Suspend</Button>
    </div>
  </form>
</OpsLayout>
