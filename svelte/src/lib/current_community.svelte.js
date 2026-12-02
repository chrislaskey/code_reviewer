// The community the person works in, as the pages and the nav show it,
// `currentCommunity.value`, reactive: asked of the application,
// `currentCommunityLoad()`, which answers null when they are in none, when
// the nav opens, after each sync, and after joining or leaving one.
import { currentCommunityGet, currentCommunityUpdate } from "./core/index.js";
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
 * Makes one of a resource's communities the current one when the
 * current one is not among them: the first. A resource is shown in the
 * current community only, so a link to one elsewhere switches there.
 * @template {{id: string, name: string}} Community
 * @param {Community[]} communities the resource's, among the person's
 * @returns {Promise<Community | null>} the community switched to; null when none was needed
 */
export async function currentCommunityUpdateToOneOf(communities) {
  const currentId = await currentCommunityIdGet();
  if (communities.length === 0 || communities.some((community) => community.id === currentId)) return null;
  await currentCommunityUpdate(communities[0].id);
  await currentCommunityLoad();
  return communities[0];
}
