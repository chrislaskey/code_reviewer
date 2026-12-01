// How many items of each feed the person has not seen, as the nav and the
// switch between the feeds show them, `feedsUnseen.value`, reactive: asked
// of the application, `feedsUnseenLoad()`, when the nav opens, after each
// sync, and after a feed is viewed. Each count stops at 10, shown as "9+".
// See docs/design/feeds.md.
import { communitiesFeedUnseenCount, personalFeedUnseenCount } from "../core/index.js";
import { currentCommunity } from "../current_community.svelte.js";

/** The count a feed stops at, as `feeds::UNSEEN_LIMIT` in Rust. */
const UNSEEN_LIMIT = 10;

/** The current community's feed's count, and the personal feed's. */
export const feedsUnseen = $state({ value: { community: 0, personal: 0 } });

/** Asks for both counts, and keeps them in `feedsUnseen`; a count it cannot read stays as it was. */
export async function feedsUnseenLoad() {
  const communityId = currentCommunity.value?.id;
  const [community, personal] = await Promise.allSettled([
    communityId ? communitiesFeedUnseenCount(communityId) : Promise.resolve({ count: 0 }),
    personalFeedUnseenCount(),
  ]);
  feedsUnseen.value = {
    community: community.status === "fulfilled" ? community.value.count : feedsUnseen.value.community,
    personal: personal.status === "fulfilled" ? personal.value.count : feedsUnseen.value.personal,
  };
}

/**
 * A count as a badge says it: "9+" at the limit, "" for none.
 * @param {number} count
 */
export function feedsUnseenLabel(count) {
  if (count <= 0) return "";
  return count >= UNSEEN_LIMIT ? `${UNSEEN_LIMIT - 1}+` : String(count);
}
