// The ops app: the staff's tools, on the web only, an entry of its own
// (ops.html) so its code is not in what the app's pages load. The web
// server gives ops.html at every path under /ops, and this mounts the
// page of the path; a link loads its page whole. See
// docs/design/multi-app.md.
import { mount } from "svelte";
import {
  OPS_HOME_PATH,
  OPS_NOTIFICATIONS_INDEX_PATH,
  OPS_SUSPENSIONS_INDEX_PATH,
  OPS_SUSPENSIONS_NEW_PATH,
} from "./routes.js";

/** @type {Record<string, () => Promise<{default: import("svelte").Component}>>} */
const PAGES = {
  [OPS_HOME_PATH]: () => import("./OpsHomePage.svelte"),
  [OPS_SUSPENSIONS_INDEX_PATH]: () =>
    import("./suspensions/OpsSuspensionsIndexPage.svelte"),
  [OPS_SUSPENSIONS_NEW_PATH]: () =>
    import("./suspensions/OpsSuspensionsNewPage.svelte"),
  [OPS_NOTIFICATIONS_INDEX_PATH]: () =>
    import("./notifications/OpsNotificationsIndexPage.svelte"),
};

const pathname = window.location.pathname.replace(/\/$/, "") || OPS_HOME_PATH;
const page = PAGES[pathname] ?? PAGES[OPS_HOME_PATH];
const target = document.getElementById("app");
if (target) page().then((loaded) => mount(loaded.default, { target }));
