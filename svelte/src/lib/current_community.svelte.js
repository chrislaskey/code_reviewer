// The community the person works in, as the pages and the nav show it,
// `currentCommunity.value`, reactive: asked of the application,
// `currentCommunityLoad()`, which answers null when they are in none, when
// the nav opens, after each sync, and after joining or leaving one.
import { currentCommunityGet } from "./core/index.js";
import { currentFeatureFlagsReload } from "./current_feature_flags.svelte.js";

/**
 * The community, with what its admins chose for it, `settings`, see
 * core/src/app/community_settings.rs.
 * @typedef {{id: string, name: string, settings: Record<string, unknown>}} Community
 */

/** The current community; null until asked and while there is none. */
export const currentCommunity = $state({ value: /** @type {Community | null} */ (null) });

/** Asks for the current community, and keeps it in `currentCommunity`. */
export async function currentCommunityLoad() {
  const before = currentCommunity.value?.id;
  currentCommunity.value = await currentCommunityGet();
  // A flag may be on for one community and not another
  if (currentCommunity.value?.id !== before) currentFeatureFlagsReload();
  return currentCommunity.value;
}

/**
 * The current community's id, for a page listing what is in it: asked
 * of the application when the nav has not yet; null when there is none.
 * @returns {Promise<string | null>}
 */
export async function currentCommunityIdGet() {
  return (currentCommunity.value ?? (await currentCommunityLoad()))?.id ?? null;
}

/**
 * The community a person writes in about a resource that is in several,
 * a reaction or a comment on a post: the current one when the resource
 * is in it, else its first; none for one in none.
 * @template {{id: string}} Community
 * @param {Community[]} communities the resource's
 * @returns {Community | undefined}
 */
export function currentCommunityOrFirst(communities) {
  return communities.find((community) => community.id === currentCommunity.value?.id) ?? communities[0];
}
