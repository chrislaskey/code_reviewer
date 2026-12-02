<!-- The person's own feed, at /users/current/feed: what others did with
     what they made, newest first, beside the switch to the community's -->
<script>
  import { t } from "ttag";
  import { personalFeedGet } from "../../../lib/core/index.js";
  import FeedsList from "../../../lib/feeds/FeedsList.svelte";
  import FeedsSwitch from "../../../lib/feeds/FeedsSwitch.svelte";
  import { Heading, Page } from "../../../lib/components/index.js";
</script>

<Page>
  <Heading level={1}>{t`Your feed`}</Heading>
  <FeedsSwitch current="personal" />
  <FeedsList load={personalFeedGet} feed="personal" />
</Page>
