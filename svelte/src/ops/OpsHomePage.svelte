<!-- The ops app's landing page, at /ops: the staff's tools. Only staff
     are given the page, see axum/src/ops.rs. -->
<script>
  import { opsCurrentStaffGet } from "./api.js";
  import { ErrorMessage, Heading, Link, Text } from "../lib/components/index.js";
  import { errorMessageOf } from "../lib/error_message.js";
  import OpsLayout from "./layouts/OpsLayout.svelte";
  import { opsNotificationsIndexUrl, opsSuspensionsIndexUrl } from "./routes.js";

  /** @type {{user_id: string, permissions: string[]} | null} */
  let staff = $state(null);
  let error = $state("");

  opsCurrentStaffGet().then(
    (answer) => (staff = answer),
    (problem) => (error = errorMessageOf(problem)),
  );
</script>

<OpsLayout>
  <Heading level={1}>Ops</Heading>
  {#if error}
    <ErrorMessage message={error} />
  {:else if staff}
    <ul class="flex flex-col gap-3">
      <li>
        <Link href={opsSuspensionsIndexUrl()}>Suspensions</Link>
        <Text tone="muted" size="sm">Take a person out of every community, and bring them back.</Text>
      </li>
      <li>
        <Link href={opsNotificationsIndexUrl()}>Notifications</Link>
        <Text tone="muted" size="sm">Every email the server sent or held back, to whom, and who caused it.</Text>
      </li>
    </ul>
  {/if}
</OpsLayout>
