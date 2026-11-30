<!-- One community, at /communities/:id, to join or leave, its members,
     and for an admin to invite someone, edit or delete, which needs a
     connection in the app -->
<script>
  import { t } from "ttag";
  import { dateFormat } from "../lib/formats.js";
  import { communitiesDelete, communitiesGet } from "../lib/core/index.js";
  import { loaded } from "../lib/loaded.svelte.js";
  import { errorMessageOf } from "../lib/error_message.js";
  import { permits } from "../lib/permitted_ids.js";
  import { navigateToUrl, pathParams } from "../lib/router.js";
  import { communitiesEditUrl, communitiesIndexUrl } from "../lib/routes.js";
  import { writableNow } from "../lib/sync_modes.svelte.js";
  import CommunitiesDeleteDialog from "./components/CommunitiesDeleteDialog.svelte";
  import CommunitiesInviteForm from "./components/CommunitiesInviteForm.svelte";
  import CommunitiesMembers from "./components/CommunitiesMembers.svelte";
  import CommunitiesMembershipButton from "./components/CommunitiesMembershipButton.svelte";
  import { Button, ErrorMessage, Heading, Link, Page, Text } from "../lib/components/index.js";

  const id = pathParams().id;
  const shown = loaded(() => communitiesGet(id), { reloadOnSync: true });
  let error = $state("");
  let deleting = $state(false);
  let busy = $state(false);

  async function remove() {
    busy = true;
    try {
      await communitiesDelete(id);
      deleting = false;
      await navigateToUrl(communitiesIndexUrl());
    } catch (problem) {
      deleting = false;
      error = errorMessageOf(problem);
    } finally {
      busy = false;
    }
  }
</script>

<Page>
  <Heading level={1}>{shown.value?.row.community.name ?? t`Community`}</Heading>

  <ErrorMessage message={error || shown.error} />
  {#if shown.value}
    {@const { community, membership } = shown.value.row}
    {@const editable = permits(shown.value.permitted_ids, "update", community.id)}
    {@const deletable = permits(shown.value.permitted_ids, "delete", community.id)}
    {@const createdOn = dateFormat(community.inserted_at)}
    {@const changeable = writableNow("app_communities", community)}
    <Text tone="muted">
      {community.visibility === "private" ? t`Private · created ${createdOn}` : t`Created ${createdOn}`}
      {#if membership}
        · {t`you are a member`}
      {/if}
    </Text>
    <div class="flex flex-wrap gap-2">
      <CommunitiesMembershipButton
        communityId={id}
        joinPolicy={community.join_policy}
        {membership}
        onchange={shown.reload}
        onerror={(problem) => (error = problem)}
      />
      {#if editable}
        <Button size="sm" href={changeable ? communitiesEditUrl(id) : undefined} disabled={!changeable}>{t`Edit`}</Button>
      {/if}
      {#if deletable}
        <Button size="sm" variant="ghost" onclick={() => (deleting = true)} disabled={!changeable}>{t`Delete`}</Button>
      {/if}
    </div>
    {#if (editable || deletable) && !changeable}
      <Text tone="muted">{t`Editing or deleting a community needs a connection.`}</Text>
    {/if}
    {#if permits(shown.value.permitted_ids, "invite", community.id)}
      <CommunitiesInviteForm communityId={id} />
    {/if}
    {#if membership}
      <CommunitiesMembers communityId={id} />
    {/if}
    <CommunitiesDeleteDialog
      community={deleting ? community : null}
      {busy}
      ondelete={remove}
      oncancel={() => (deleting = false)}
    />
  {/if}

  <Link href={communitiesIndexUrl()}>{t`Back to communities`}</Link>
</Page>
