<!-- A community's feed, at /communities/:id/feed: what its members do
     there, newest first, beside the switch to the person's own feed -->
<script>
  import { t } from "ttag";
  import { communitiesFeedGet, communitiesGet } from "../../lib/core/index.js";
  import FeedsList from "../../lib/feeds/FeedsList.svelte";
  import FeedsSwitch from "../../lib/feeds/FeedsSwitch.svelte";
  import { loaded } from "../../lib/loaded.svelte.js";
  import { pathParams } from "../../lib/router.js";
  import { Heading, Page } from "../../lib/components/index.js";

  const id = pathParams().id;
  const shown = loaded(() => communitiesGet(id));
</script>

<Page>
  <Heading level={1}>{shown.value?.row.community.name ?? t`Community`}</Heading>
  <FeedsSwitch current="community" communityId={id} />
  <FeedsList load={(filter) => communitiesFeedGet(id, filter)} feed="community" communityId={id} />
</Page>
