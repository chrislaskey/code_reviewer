<!-- Every community, at /communities, each to show, to join, or for a
     member to make current: the invites to the person first, then the current one as a row to its
     page, then a search by name of all of them or only the person's own,
     a page at a time, see docs/design/search.md -->
<script>
  import { t } from "ttag";
  import { communitiesList, onSynced } from "../lib/core/index.js";
  import { loaded } from "../lib/loaded.svelte.js";
  import { PagedSearch } from "../lib/paged_search.svelte.js";
  import { communitiesNewUrl, communitiesShowUrl } from "../lib/routes.js";
  import CommunitiesCurrentRow from "./components/CommunitiesCurrentRow.svelte";
  import CommunitiesInvites from "./components/CommunitiesInvites.svelte";
  import CommunitiesCurrentButton from "./components/CommunitiesCurrentButton.svelte";
  import CommunitiesJoinButton from "./components/CommunitiesJoinButton.svelte";
  import { joinRequestFor, joinRequestsOfPerson } from "./join_requests.js";
  import { Badge, Button, ErrorMessage, Heading, Input, Link, Page, Panel, Text } from "../lib/components/index.js";

  const joinRequests = loaded(joinRequestsOfPerson, { reloadOnSync: true });
  let error = $state("");
  let name = $state("");
  let onlyMine = $state(false);

  const FILTER_CHOICES = [
    { onlyMine: false, label: t`All` },
    { onlyMine: true, label: t`My communities` },
  ];

  const search = new PagedSearch((offset, limit) =>
    communitiesList({ name, membership: onlyMine ? "mine" : "all", offset, limit }),
  );

  /** Nothing to find at all: no community, with no search or filter to blame. */
  let none = $derived(search.total === 0 && name === "" && !onlyMine);

  /** @param {boolean} chosen */
  function chooseFilter(chosen) {
    onlyMine = chosen;
    search.startOverFromTop();
  }

  function reload() {
    search.startOver();
    joinRequests.reload();
  }

  $effect(() => onSynced(() => search.startOver()));
  $effect(() => () => search.stopWaiting());
  search.startOver();
</script>

<Page>
  <div class="flex items-center justify-between gap-4">
    <Heading level={1}>{t`Communities`}</Heading>
    <Button variant="primary" size="sm" href={communitiesNewUrl()}>{t`New community`}</Button>
  </div>

  <CommunitiesInvites onjoin={reload} />

  <CommunitiesCurrentRow />

  <ErrorMessage message={error || search.error} />

  {#if none}
    <Text tone="muted">{t`No communities yet.`}</Text>
  {:else if search.total !== null}
    <Input
      type="search"
      bind:value={name}
      oninput={() => search.startOverAfterPause()}
      placeholder={t`Search communities`}
      aria-label={t`Search communities`}
    />
    <div class="join">
      {#each FILTER_CHOICES as choice (choice.onlyMine)}
        <Button
          size="sm"
          variant={onlyMine === choice.onlyMine ? "primary" : "default"}
          class="join-item"
          aria-pressed={onlyMine === choice.onlyMine}
          onclick={() => chooseFilter(choice.onlyMine)}
        >
          {choice.label}
        </Button>
      {/each}
    </div>
    {#if search.total === 0 && name !== ""}
      <Text tone="muted">{t`No community has that in its name.`}</Text>
    {:else if search.total === 0}
      <Text tone="muted">{t`You are not in a community yet.`}</Text>
    {/if}
  {/if}

  <ul class="flex flex-col gap-3">
    {#each search.listed as { community, membership } (community.id)}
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
        {#if membership}
          <CommunitiesCurrentButton communityId={community.id} onerror={(problem) => (error = problem)} />
        {:else}
          <CommunitiesJoinButton
            communityId={community.id}
            joinPolicy={community.join_policy}
            joinRequest={joinRequestFor(joinRequests.value, community.id)}
            onchange={reload}
            onerror={(problem) => (error = problem)}
          />
        {/if}
      </Panel>
    {/each}
  </ul>
  {#if search.listed.length < (search.total ?? 0)}
    <Button class="self-center" onclick={() => search.loadMore()}>{t`Show more`}</Button>
  {/if}
</Page>
