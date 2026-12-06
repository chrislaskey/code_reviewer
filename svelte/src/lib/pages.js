// The app's pages, each at its path from routes.js: the router (router.js)
// shows them beside the template's own. A page is loaded the first time it
// is visited, so each page's code stays a chunk of its own. Every app
// edits this list, a line per page, and may change where a person lands
// after signing in, pageAfterSignInUrl.
import {
  FORUM_INDEX_PATH,
  HOME_PATH,
  PROFILE_EDIT_PATH,
  PUBLIC_HOME_PATH,
  REVIEWS_NEW_PATH,
  REVIEWS_SHOW_PATH,
  SESSIONS_INDEX_PATH,
  SESSIONS_NEW_PATH,
  SESSIONS_SHOW_PATH,
  SESSIONS_DIRECTORIES_EDIT_PATH,
  SETTINGS_INDEX_PATH,
  SUPPORT_INDEX_PATH,
  TRACES_NEW_PATH,
  TRACES_SHOW_PATH,
  homeUrl,
} from "./routes.js";

/** @type {Record<string, () => Promise<unknown>>} */
export const APP_PAGES = {
  [PUBLIC_HOME_PATH]: () => import("../home/HomePage.svelte"),
  [HOME_PATH]: () => import("../home/HomePage.svelte"),
  [PROFILE_EDIT_PATH]: () => import("../profile/ProfileEditPage.svelte"),
  [SETTINGS_INDEX_PATH]: () => import("../settings/SettingsIndexPage.svelte"),
  [SUPPORT_INDEX_PATH]: () => import("../support/SupportIndexPage.svelte"),
  [FORUM_INDEX_PATH]: () => import("../forum/ForumIndexPage.svelte"),
  [REVIEWS_NEW_PATH]: () => import("../reviews/ReviewsNewPage.svelte"),
  [REVIEWS_SHOW_PATH]: () => import("../reviews/ReviewsShowPage.svelte"),
  [SESSIONS_INDEX_PATH]: () => import("../sessions/SessionsIndexPage.svelte"),
  [SESSIONS_NEW_PATH]: () => import("../sessions/SessionsNewPage.svelte"),
  [SESSIONS_SHOW_PATH]: () => import("../sessions/SessionsShowPage.svelte"),
  [SESSIONS_DIRECTORIES_EDIT_PATH]: () => import("../sessions/directories/SessionsDirectoriesEditPage.svelte"),
  [TRACES_NEW_PATH]: () => import("../traces/TracesNewPage.svelte"),
  [TRACES_SHOW_PATH]: () => import("../traces/TracesShowPage.svelte"),
};

// The server setting each app's pages require, by the path they are
// under: when it is false, the nav shows no tab for them and the router
// redirects their paths to Home.
/** @type {Record<string, string>} */
export const APP_PAGES_REQUIRED_SETTINGS = {
  [SUPPORT_INDEX_PATH]: "support",
  [FORUM_INDEX_PATH]: "forum",
};

// The app's pages a person reaches from an email or a browser, such as a
// link to confirm something, which the setup guide never opens before:
// the router asks about it on the next page instead, see
// docs/design/setup-guide.md. The template's own are in router.js.
/** @type {string[]} */
export const APP_PAGES_SETUP_GUIDE_PASSED = [];

/**
 * Where a person lands once signed in, signed up, or started as a guest:
 * Home. An app may send them elsewhere, for everyone or person by person.
 * @returns {string}
 */
export function pageAfterSignInUrl() {
  return homeUrl();
}
