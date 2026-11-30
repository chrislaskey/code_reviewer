<!-- Every community, at /communities, each to show, join or leave: the
     invites to the person first, then the current one as a row to its
     page, then all of them or only the person's own -->
<script>
  import { t } from "ttag";
  import { communitiesList } from "../lib/core/index.js";
  import { loaded } from "../lib/loaded.svelte.js";
  import { communitiesNewUrl, communitiesShowUrl } from "../lib/routes.js";
  import CommunitiesCurrentRow from "./components/CommunitiesCurrentRow.svelte";
  import CommunitiesInvites from "./components/CommunitiesInvites.svelte";
  import CommunitiesMembershipButton from "./components/CommunitiesMembershipButton.svelte";
  import { joinRequestFor, joinRequestsOfPerson } from "./join_requests.js";
  import { Badge, Button, ErrorMessage, Heading, Link, Page, Panel, Text } from "../lib/components/index.js";

  const communities = loaded(communitiesList, { reloadOnSync: true });
  const joinRequests = loaded(joinRequestsOfPerson, { reloadOnSync: true });
  let error = $state("");
  let onlyMine = $state(false);

  const FILTER_CHOICES = [
    { onlyMine: false, label: t`All` },
    { onlyMine: true, label: t`My communities` },
  ];

  let rows = $derived(
    (communities.value?.rows ?? []).filter(({ membership }) => !onlyMine || membership),
  );
</script>

<Page>
  <div class="flex items-center justify-between gap-4">
    <Heading level={1}>{t`Communities`}</Heading>
    <Button variant="primary" size="sm" href={communitiesNewUrl()}>{t`New community`}</Button>
  </div>

  <CommunitiesInvites onjoin={communities.reload} />

  <CommunitiesCurrentRow />

  <ErrorMessage message={error || communities.error} />

  {#if communities.value?.rows.length === 0}
    <Text tone="muted">{t`No communities yet.`}</Text>
  {:else if communities.value}
    <div class="join">
      {#each FILTER_CHOICES as choice (choice.onlyMine)}
        <Button
          size="sm"
          variant={onlyMine === choice.onlyMine ? "primary" : "default"}
          class="join-item"
          aria-pressed={onlyMine === choice.onlyMine}
          onclick={() => (onlyMine = choice.onlyMine)}
        >
          {choice.label}
        </Button>
      {/each}
    </div>
    {#if rows.length === 0}
      <Text tone="muted">{t`You are not in a community yet.`}</Text>
    {/if}
  {/if}

  <ul class="flex flex-col gap-3">
    {#each rows as { community, membership } (community.id)}
      <Panel as="li" layout="row" class="justify-between gap-4">
        <span>
          <Link href={communitiesShowUrl(community.id)}>{community.name}</Link>
          {#if community.visibility === "private"}
            <Badge tone="ghost">{t`Private`}</Badge>
          {/if}
          {#if membership && !onlyMine}
            <Text as="span" tone="muted">· {t`member`}</Text>
          {/if}
        </span>
        <CommunitiesMembershipButton
          communityId={community.id}
          joinPolicy={community.join_policy}
          {membership}
          joinRequest={joinRequestFor(joinRequests.value, community.id)}
          onchange={() => {
            communities.reload();
            joinRequests.reload();
          }}
          onerror={(problem) => (error = problem)}
        />
      </Panel>
    {/each}
  </ul>
</Page>
