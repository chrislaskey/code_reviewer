<!-- Editing a community, at /communities/:id/edit: its name, who finds
     it and how others join; done, it shows the community. Making it
     private hides it from all but its members. Its reactions are saved
     on their own. It needs a connection in the app, so the forms wait
     for one. -->
<script>
  import { t } from "ttag";
  import { FormError, communitiesGet, communitiesUpdate } from "../lib/core/index.js";
  import { errorMessageOf } from "../lib/error_message.js";
  import { navigateToUrl, pathParams } from "../lib/router.js";
  import { communitiesShowUrl } from "../lib/routes.js";
  import { writableNow } from "../lib/sync_modes.svelte.js";
  import CommunitiesForm from "./components/CommunitiesForm.svelte";
  import CommunitiesReactionsForm from "./components/CommunitiesReactionsForm.svelte";
  import { ErrorMessage, Heading, Link, Page, Text } from "../lib/components/index.js";

  const id = pathParams().id;
  /** @type {Record<string, any> | null} */
  let community = $state(null);
  let name = $state("");
  let visibility = $state("");
  let joinPolicy = $state("");
  /** @type {Record<string, string[]>} */
  let errors = $state({});
  let error = $state("");
  let busy = $state(false);

  async function load() {
    try {
      community = (await communitiesGet(id)).row.community;
      name = community?.name ?? "";
      visibility = community?.visibility ?? "public";
      joinPolicy = community?.join_policy ?? "open";
    } catch (problem) {
      error = errorMessageOf(problem);
    }
  }

  async function save() {
    busy = true;
    errors = {};
    error = "";
    try {
      await communitiesUpdate(id, { name, visibility, join_policy: joinPolicy });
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
    <CommunitiesForm
      bind:name
      bind:visibility
      bind:joinPolicy
      submitText={t`Save`}
      {errors}
      {error}
      {busy}
      disabled={!changeable}
      onsubmit={save}
    />
    {#if community.visibility === "public" && visibility === "private"}
      <Text tone="muted">{t`Once private, only its members see it. Invite others to join.`}</Text>
    {/if}
    <CommunitiesReactionsForm {community} disabled={!changeable} />
  {:else if error}
    <ErrorMessage message={error} />
  {/if}
  <Link href={communitiesShowUrl(id)}>{t`Back to the community`}</Link>
</Page>
