<!-- Editing a community, at /communities/:id/edit; done, it shows the
     community. It needs a connection in the app, so the form waits for
     one. -->
<script>
  import { t } from "ttag";
  import { FormError, communitiesGet, communitiesUpdate } from "../lib/core/index.js";
  import { errorMessageOf } from "../lib/error_message.js";
  import { navigateToUrl, pathParams } from "../lib/router.js";
  import { communitiesShowUrl } from "../lib/routes.js";
  import { writableNow } from "../lib/sync_modes.svelte.js";
  import CommunitiesForm from "./components/CommunitiesForm.svelte";
  import { ErrorMessage, Heading, Link, Page, Text } from "../lib/components/index.js";

  const id = pathParams().id;
  /** @type {Record<string, any> | null} */
  let community = $state(null);
  let name = $state("");
  /** @type {Record<string, string[]>} */
  let errors = $state({});
  let error = $state("");
  let busy = $state(false);

  async function load() {
    try {
      community = (await communitiesGet(id)).row.community;
      name = community?.name ?? "";
    } catch (problem) {
      error = errorMessageOf(problem);
    }
  }

  async function save() {
    busy = true;
    errors = {};
    error = "";
    try {
      await communitiesUpdate(id, name);
      await navigateToUrl(communitiesShowUrl(id));
    } catch (problem) {
      if (problem instanceof FormError) errors = problem.errors;
      error = errorMessageOf(problem);
    } finally {
      busy = false;
    }
  }

  load();
</script>

<Page>
  <Heading level={1}>{t`Edit community`}</Heading>
  {#if community}
    {@const changeable = writableNow("app_communities", community)}
    {#if !changeable}
      <Text tone="muted">{t`Editing a community needs a connection.`}</Text>
    {/if}
    <CommunitiesForm bind:name submitText={t`Save`} {errors} {error} {busy} disabled={!changeable} onsubmit={save} />
  {:else if error}
    <ErrorMessage message={error} />
  {/if}
  <Link href={communitiesShowUrl(id)}>{t`Back to the community`}</Link>
</Page>
