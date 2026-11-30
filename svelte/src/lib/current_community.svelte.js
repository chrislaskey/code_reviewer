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
