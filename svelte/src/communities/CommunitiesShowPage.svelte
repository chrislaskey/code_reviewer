<!-- One community, at /communities/:id, to join or ask to join, and for
     a member to make current or leave, asked first; its members, and for an admin the requests to join, an invite, Edit
     and Delete, which need a connection in the app -->
<script>
  import { t } from "ttag";
  import { dateFormat } from "../lib/formats.js";
  import { communitiesDelete, communitiesGet, membershipsDelete } from "../lib/core/index.js";
  import { loaded } from "../lib/loaded.svelte.js";
  import { errorMessageOf } from "../lib/error_message.js";
  import { FEEDS_ENABLED } from "../lib/feeds/feeds_kinds.js";
  import { permits } from "../lib/permitted_ids.js";
  import { navigateToUrl, pathParams } from "../lib/router.js";
  import { communitiesEditUrl, communitiesFeedShowUrl, communitiesIndexUrl } from "../lib/routes.js";
  import { writableNow } from "../lib/sync_modes.svelte.js";
  import { currentCommunity, currentCommunityLoad } from "../lib/current_community.svelte.js";
  import CommunitiesInviteForm from "./components/CommunitiesInviteForm.svelte";
  import CommunitiesJoinRequests from "./components/CommunitiesJoinRequests.svelte";
  import CommunitiesMembers from "./components/CommunitiesMembers.svelte";
  import CommunitiesCurrentButton from "./components/CommunitiesCurrentButton.svelte";
  import CommunitiesJoinButton from "./components/CommunitiesJoinButton.svelte";
  import { joinRequestFor, joinRequestsOfPerson } from "./join_requests.js";
  import { Button, ConfirmDialog, ErrorMessage, Heading, Link, Page, Text } from "../lib/components/index.js";

  const id = pathParams().id;
  const shown = loaded(() => communitiesGet(id), { reloadOnSync: true });
  const joinRequests = loaded(joinRequestsOfPerson, { reloadOnSync: true });
  /** Counts the members joined by an approval, so the members list asks again. */
  let approvals = $state(0);
  let error = $state("");
  let deleting = $state(false);
  let leaving = $state(false);
  let busy = $state(false);

  async function leave() {
    busy = true;
    try {
      await membershipsDelete(id);
      leaving = false;
      currentCommunityLoad().catch(() => (currentCommunity.value = null));
      await shown.reload();
    } catch (problem) {
      leaving = false;
      error = errorMessageOf(problem);
    } finally {
      busy = false;
    }
  }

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
      {#if membership}
        {#if FEEDS_ENABLED}
          <Button size="sm" href={communitiesFeedShowUrl(id)}>{t`Feed`}</Button>
        {/if}
        <CommunitiesCurrentButton communityId={id} onerror={(problem) => (error = problem)} />
        <Button size="sm" variant="ghost" onclick={() => (leaving = true)}>{t`Leave`}</Button>
      {:else}
        <CommunitiesJoinButton
          communityId={id}
          joinPolicy={community.join_policy}
          joinRequest={joinRequestFor(joinRequests.value, id)}
          onchange={() => {
            shown.reload();
            joinRequests.reload();
          }}
          onerror={(problem) => (error = problem)}
        />
      {/if}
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
    {#if permits(shown.value.permitted_ids, "join_requests_list", community.id)}
      <CommunitiesJoinRequests
        communityId={id}
        answerable={permits(shown.value.permitted_ids, "join_requests_update", community.id)}
        onapprove={() => (approvals += 1)}
      />
    {/if}
    {#if permits(shown.value.permitted_ids, "invite", community.id)}
      <CommunitiesInviteForm communityId={id} />
    {/if}
    {#if membership}
      {#key approvals}
        <CommunitiesMembers communityId={id} />
      {/key}
    {/if}
    {#if leaving}
      <ConfirmDialog
        title={t`Leave ${community.name}?`}
        confirmLabel={t`Leave community`}
        cancelLabel={t`Stay`}
        variant="danger"
        {busy}
        onconfirm={leave}
        oncancel={() => (leaving = false)}
      >
        <Text>{t`Your reactions and comments in it are removed.`}</Text>
      </ConfirmDialog>
    {/if}
    {#if deleting}
      <ConfirmDialog
        title={t`Delete ${community.name}?`}
        confirmLabel={t`Delete community`}
        cancelLabel={t`Keep`}
        variant="danger"
        {busy}
        onconfirm={remove}
        oncancel={() => (deleting = false)}
      >
        <Text>{t`Every member leaves it, and everything in it is taken out of it.`}</Text>
      </ConfirmDialog>
    {/if}
  {/if}

  <Link href={communitiesIndexUrl()}>{t`Back to communities`}</Link>
</Page>
