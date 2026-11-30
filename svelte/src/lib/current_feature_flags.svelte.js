// The keys of the feature flags on for the person in the community they
// work in, `currentFeatureFlags.value`, reactive: worked out in Rust from
// the server's settings, the same on the web and in the app, offline
// too, see "Feature flags" in docs/design/permissions.md. Asked once,
// `currentFeatureFlagsLoad()`, and asked again when the server's settings
// change or the person works in another community. A page checks
// `currentFeatureFlags.value.includes("app_comments_threads")`.
import { featureFlagsCurrentList, onServersCurrentChanged } from "./core/index.js";

/** The keys on; none until asked. */
export const currentFeatureFlags = $state({ value: /** @type {string[]} */ ([]) });

let asked = false;
let listening = false;

/** Asks for the flags on, and keeps them in `currentFeatureFlags`. */
export async function currentFeatureFlagsLoad() {
  asked = true;
  if (!listening) {
    listening = true;
    onServersCurrentChanged(() => currentFeatureFlagsReload());
  }
  currentFeatureFlags.value = await featureFlagsCurrentList();
  return currentFeatureFlags.value;
}

/** Asks again, once a page asked: after another community or new settings. */
export function currentFeatureFlagsReload() {
  if (!asked) return Promise.resolve(currentFeatureFlags.value);
  return currentFeatureFlagsLoad().catch(() => currentFeatureFlags.value);
}
