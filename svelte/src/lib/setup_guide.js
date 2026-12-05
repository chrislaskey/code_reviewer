// The setup guide's checks, see docs/design/setup-guide.md: whether to
// open the guide at a moment, and which required steps are not done.
// Each asks app_core's one function, setupGuideGet, so the hooks, the
// settings page's link and a page that enforces setup never disagree.
// The router asks at `app_opened`, the account pages at `signed_in`.
import { setupGuideGet } from "./core/index.js";
import { setupIndexUrl, setupShowUrl } from "./routes.js";

/**
 * Where to go at a moment: the setup guide, ending at `returnTo`, when
 * the app opens it now, else `returnTo` itself. On an error too, so a
 * failing check never stands in the way.
 * @param {"app_opened" | "signed_in"} moment
 * @param {string} returnTo
 * @returns {Promise<string>}
 */
export async function setupGuideUrlAt(moment, returnTo) {
  try {
    const guide = await setupGuideGet(moment);
    return guide.shown ? setupIndexUrl({ from: moment, returnTo }) : returnTo;
  } catch {
    return returnTo;
  }
}

/** @type {Promise<string[]> | null} */
let requiredPending = null;

/**
 * The keys of the required steps not done, in order, kept until the
 * guide changes something, `setupGuideRequiredForget`.
 * @returns {Promise<string[]>}
 */
export function setupGuideRequiredPending() {
  requiredPending ??= setupGuideGet("required_check").then(
    (guide) => guide.required_pending,
    (problem) => {
      requiredPending = null;
      throw problem;
    },
  );
  return requiredPending;
}

/**
 * The first required step not done, ending at `returnTo`, or null when
 * they are all done: for a page that redirects until setup is done.
 * @param {string} returnTo
 * @returns {Promise<string | null>}
 */
export async function setupGuideRequiredUrl(returnTo) {
  const [first] = await setupGuideRequiredPending();
  return first ? setupShowUrl(first, { returnTo }) : null;
}

/** Forgets the required steps kept, after the guide changed something. */
export function setupGuideRequiredForget() {
  requiredPending = null;
}
