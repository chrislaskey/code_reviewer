// app_core over the Tauri app's commands (../../../../tauri/src/).
import { addPluginListener, invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { FormError } from "./form_error.js";

/** The user signed in on this device; null when nobody is. */
export function currentUserGet() {
  return invoke("current_user_get");
}

/**
 * The signed-in user's new name, written on this device and synced when it next can.
 * @param {string} name
 */
export function currentUserUpdate(name) {
  return invoke("current_user_update", { name });
}

/** The community the person works in on this device; null when they are in none. */
export function currentCommunityGet() {
  return invoke("current_community_get");
}

/** The keys of the feature flags on for the person in the community they work in. @returns {Promise<string[]>} */
export function featureFlagsCurrentList() {
  return invoke("feature_flags_current_list");
}

/** @param {string} communityId one the person is a member of */
export function currentCommunityUpdate(communityId) {
  return invoke("current_community_update", { communityId });
}

/**
 * A command, whose error, `{error, errors}`, is thrown as the browser's
 * would be: a FormError when fields were wrong, else an Error.
 * @param {string} command
 * @param {import("@tauri-apps/api/core").InvokeArgs} [args]
 * @param {import("@tauri-apps/api/core").InvokeOptions} [options]
 */
async function invoke(command, args, options) {
  try {
    return await tauriInvoke(command, args, options);
  } catch (problem) {
    throw errorOf(problem);
  }
}

/**
 * A command's `{error, errors, code, entitlement}` as an Error; anything
 * else as it is.
 * @param {unknown} problem
 */
function errorOf(problem) {
  if (problem && typeof problem === "object" && "error" in problem) {
    const { error, errors, code, entitlement } =
      /** @type {{error: string, errors?: Record<string, string[]>, code?: string, entitlement?: string}} */ (problem);
    return errors ? new FormError(error, errors) : Object.assign(new Error(error), { code, entitlement });
  }
  return problem;
}

/**
 * Where to PUT the picture the person picked, asked of the web server.
 * @param {string} contentType
 * @param {number} size in bytes
 * @returns {Promise<{upload_url: string, content_type: string, key: string}>}
 */
export function avatarsUploadsCreate(contentType, size) {
  return invoke("avatars_uploads_create", { contentType, size });
}

/**
 * Makes the uploaded file the user's picture, on the web server, and
 * here at once; answers the user.
 * @param {string} key
 */
export function avatarsUpdate(key) {
  return invoke("avatars_update", { key });
}

// The app asks for no password at a sign-in: it happens in the system
// browser, on the web's sign-in page, which ends by showing a code the
// person pastes into the app, see accountsSignInStart.

/** @param {string} _email */
export function accountsSignIn(_email) {
  return Promise.reject(new Error("in the app, sign in from the accounts page"));
}

/** @param {string} _pending @param {string} _code */
export function accountsCode(_pending, _code) {
  return Promise.reject(new Error("in the app, sign in from the accounts page"));
}

/** @param {string} _pending @param {string} [_challenge] */
export function accountsSignInConfirm(_pending, _challenge) {
  return Promise.reject(new Error("in the app, sign in from the accounts page"));
}

/** @param {string} _email @param {string} _password @param {string} [_challenge] */
export function accountsSignInPassword(_email, _password, _challenge) {
  return Promise.reject(new Error("in the app, sign in from the accounts page"));
}

/**
 * Whether the signed-in person has a password, asked of the server, so
 * only when online.
 * @returns {Promise<{is_set: boolean}>}
 */
export function accountsPasswordGet() {
  return invoke("accounts_password_get");
}

/**
 * The signed-in person's password, kept by the server, so only when online.
 * @param {string} password
 */
export function accountsPasswordUpdate(password) {
  return invoke("accounts_password_update", { password });
}

/**
 * The signed-in person's preferences, kept on this device and synced:
 * `locale`, the language chosen, and `theme`, the theme chosen,
 * each null to follow the device.
 * @returns {Promise<{locale: string | null, theme: string | null, notifications_email: string | null, notifications_push: string | null}>}
 */
export function accountsPreferencesGet() {
  return invoke("accounts_preferences_get");
}

/**
 * One of the signed-in person's preferences, null for its default,
 * written on this device and synced when it next can, then all of them.
 * @param {"locale" | "theme" | "notifications_email" | "notifications_push"} key
 * @param {unknown} value
 * @returns {Promise<{locale: string | null, theme: string | null, notifications_email: string | null, notifications_push: string | null}>}
 */
export function accountsPreferencesUpdate(key, value) {
  return invoke("accounts_preferences_update", { key, value });
}

/**
 * Whether this device can be notified when the app is closed: an iPhone
 * (../../../../tauri/src/accounts/push_tokens.rs).
 * @returns {Promise<boolean>}
 */
export function accountsPushTokensAvailable() {
  return invoke("accounts_push_tokens_available");
}

/** Asks the person's permission, the first time, then gives the server this phone's push token. */
export function accountsPushTokensUpdate() {
  return invoke("accounts_push_tokens_update");
}

/**
 * Opens the system's notification settings for this app: this app's page
 * in an iPhone's Settings, or the Notifications pane of a Mac's System
 * Settings (../../../../tauri/src/notifications_settings.rs).
 */
export function notificationsSettingsOpen() {
  return invoke("notifications_settings_open");
}

/**
 * Calls back with the page a tapped notification opens, also when the
 * tap launched the app; nothing on a device that is not pushed to.
 * @param {(path: string) => unknown} callback
 */
export async function onPushTapped(callback) {
  if (!(await accountsPushTokensAvailable())) return;
  await addPluginListener("notifications", "notificationClicked", (/** @type {any} */ tapped) => {
    const path = tapped?.data?.path;
    if (typeof path === "string" && path.startsWith("/")) callback(path);
  });
  await tauriInvoke("plugin:notifications|set_click_listener_active", { active: true });
}

/** @param {string} _pending */
export function accountsCodeResend(_pending) {
  return Promise.reject(new Error("in the app, sign in from the accounts page"));
}

/**
 * Opens the browser on the web's sign-in page, with the email filled in
 * for an account signed out on this device, and waits for its code;
 * on an iPhone the page opens in the sign-in sheet over the app,
 * answered `{in_sheet: true}`, which returns the code itself.
 * @param {string} [email]
 * @param {string} [serverId] the server to sign in to, the default one when none
 * @returns {Promise<{in_sheet: boolean}>}
 */
export function accountsSignInStart(email, serverId) {
  return invoke("accounts_sign_in_start", { email: email || null, serverId: serverId || null });
}

/**
 * Makes the server's first account, in the app that runs the server, and
 * signs this device in to it. Refused once the server has an account.
 * @param {string} email
 * @param {string} password
 * @param {string} passwordAgain
 */
export function firstAccountCreate(email, password, passwordAgain) {
  return invoke("first_account_create", { email, password, passwordAgain });
}

/** The sign-in waiting on the browser, `{email, started_at}`, or null. */
export function accountsSignInPending() {
  return invoke("accounts_sign_in_pending");
}

/**
 * Exchanges the code the browser showed for the session, which becomes
 * the active account: `{outcome: "signed_in", user}`. On a device with a
 * local user, and an account new to it, nothing is done yet and it
 * answers `{outcome: "pending_move", email, items}`: the person chooses
 * localUsersMove or localUsersKeepSeparate.
 * @param {string} code
 * @returns {Promise<{outcome: "signed_in", user: object} | {outcome: "pending_move", email: string, items: number}>}
 */
export function accountsSignInFinish(code) {
  return invoke("accounts_sign_in_finish", { code });
}

export function accountsSignInCancel() {
  return invoke("accounts_sign_in_cancel");
}

/**
 * Calls back when the code came back to the app by itself, from the
 * desktop's browser or the iPhone's sign-in sheet, and the sign-in
 * finished: `{result: "finished", finished}`, with what
 * accountsSignInFinish answers, or `{result: "failed", error}`; or
 * `{result: "cancelled"}` when the person closed the iPhone's sheet.
 * Failed and cancelled end the sheet's sign-in.
 * @param {(returned: {result: "finished", finished: any} | {result: "failed", error: string} | {result: "cancelled"}) => void} callback
 * @returns {() => void} stops listening
 */
export function onAccountsSignInReturned(callback) {
  const stopping = listen("accounts-sign-in-returned", (event) => callback(/** @type {any} */ (event.payload)));
  return () => {
    stopping.then((stop) => stop());
  };
}

/**
 * Syncs what waits first, then signs out and closes the account, whose
 * data stays on the device for the next sign-in.
 */
export function accountsSignOut() {
  return invoke("accounts_sign_out");
}

/** The app keeps the accounts signed in on this device, see deviceAccountsList. */
export const hasDeviceAccounts = true;

export function deviceAccountsList() {
  return invoke("device_accounts_list");
}

/**
 * Makes a signed-in account the active one, which then syncs. Answers
 * `{user, last_visited_page}`, the page they were last on in that
 * account, or null for none.
 * @param {string} id the account's id on this device
 */
export function deviceAccountsSwitch(id) {
  return invoke("device_accounts_switch", { id });
}

/**
 * Switches to the next signed-in account, in the order they were added to
 * this device, which then syncs. Answers `{user, last_visited_page}`, as
 * deviceAccountsSwitch, or null when no other account is signed in.
 */
export function deviceAccountsSwitchNext() {
  return invoke("device_accounts_switch_next");
}

/** The active account's last visited page, such as `/posts?page=2`, or null for none. */
export function lastVisitedPageGet() {
  return invoke("last_visited_page_get");
}

/**
 * Keeps the page as the active account's last visited page.
 * @param {string} path the path with its query, such as `/posts?page=2`
 */
export function lastVisitedPageUpdate(path) {
  return invoke("last_visited_page_update", { path });
}

/** Closes the active account, which stays signed in, before adding another. */
export function deviceAccountsDeactivate() {
  return invoke("device_accounts_deactivate");
}

/**
 * Removes an account and its data from this device. Answers
 * `{outcome: "removed"}`, or, when a change would be lost and the person
 * has not chosen to lose it, `{outcome: "changes_would_be_lost", pending,
 * conflicts}` with nothing done.
 * @param {string} id the account's id on this device
 * @param {boolean} losingChanges
 */
export function deviceAccountsRemove(id, losingChanges) {
  return invoke("device_accounts_remove", { id, losingChanges });
}

/**
 * The server the pages are on: the active account's, else the app's own.
 * `default` is whether it is the app's own, the only one that sells;
 * `settings` what it offers, as the device last fetched them.
 * @returns {Promise<{display_name: string, host: string, default: boolean, settings: {accounts_sign_up: boolean, accounts_sign_in_code: boolean, accounts_purchasing: boolean, support: boolean, forum: boolean, communities: "multiple" | "single", feature_flags: Record<string, {user_ids: string[], community_ids: string[], percent: number, everyone: boolean}>}}>}
 */
export function serversCurrentGet() {
  return invoke("servers_current_get");
}

/**
 * Calls back when the current server's settings changed, fetched after a
 * sync whose answers carried another version.
 * @param {() => void} callback
 * @returns {() => void} stops listening
 */
export function onServersCurrentChanged(callback) {
  const stopping = listen("servers-current-changed", () => callback());
  return () => {
    stopping.then((stop) => stop());
  };
}

/**
 * Which servers other than the build's default the app may sign in to:
 * "none", "listed_only" or "any".
 * @returns {Promise<"none" | "listed_only" | "any">}
 */
export function multiServerGet() {
  return invoke("multi_server_get");
}

/**
 * Keeps a server checked with serversGet, checked again, for a sign-in
 * to start there: `{id, url}`.
 * @param {string} url
 */
export function deviceServersCreate(url) {
  return invoke("device_servers_create", { url });
}

/**
 * Checks a server other than the build's default, before signing in
 * there: `{url, name, display_name, listing}`, the URL as its origin and
 * `listing` one of "default", "listed", "unlisted" or "unchecked"; refused
 * for a server of another app or protocol version.
 * @param {string} url
 */
export function serversGet(url) {
  return invoke("servers_get", { url });
}

// Trial users are the web's; a device has a local user instead.

export function accountsTrialGet() {
  return Promise.resolve(false);
}

export function accountsTrialCreate() {
  return Promise.reject(new Error("only the web has trials"));
}

// Purchasing is the web server's: these commands ask its API as the
// signed-in person (../../../../tauri/src/purchasing.rs). Stripe's pages open
// in the system browser, so a checkout and the portal answer no `url`.

export function accountsProductsList() {
  return invoke("accounts_products_list");
}

/** @param {string} id */
export function accountsProductsGet(id) {
  return invoke("accounts_products_get", { id });
}

/** @param {string} priceId */
export function accountsCheckoutsCreate(priceId) {
  return invoke("accounts_checkouts_create", { priceId });
}

/** @param {string} id */
export function accountsCheckoutsGet(id) {
  return invoke("accounts_checkouts_get", { id });
}

export function accountsPurchasesList() {
  return invoke("accounts_purchases_list");
}

/** @param {string} id */
export function accountsPurchasesGet(id) {
  return invoke("accounts_purchases_get", { id });
}

export function accountsSubscriptionsList() {
  return invoke("accounts_subscriptions_list");
}

/** @param {string} id */
export function accountsSubscriptionsGet(id) {
  return invoke("accounts_subscriptions_get", { id });
}

/**
 * @param {string} id
 * @param {object} change
 */
export function accountsSubscriptionsUpdate(id, change) {
  return invoke("accounts_subscriptions_update", { id, change });
}

/** @param {string} id */
export function accountsSubscriptionsPortalCreate(id) {
  return invoke("accounts_subscriptions_portal_create", { id });
}

// A local user: someone using the app on this device without signing
// up, see docs/design/accounts-local-and-trial-users.md.

/**
 * Whether the accounts page offers Skip.
 * @returns {Promise<boolean>}
 */
export function localUsersCanCreate() {
  return invoke("local_users_can_create");
}

/** Skip: makes the device's local user and opens the app as them. */
export function localUsersCreate() {
  return invoke("local_users_create");
}

/** Moves what the local user made into the account of the pending move. */
export function localUsersMove() {
  return invoke("local_users_move");
}

/** Adds the account of the pending move beside the local user. */
export function localUsersKeepSeparate() {
  return invoke("local_users_keep_separate");
}


/** How long a search waits for a pause in typing: each a local read. */
export const searchWaitMs = 50;

/**
 * The communities the user sees that pass the filter, by name, each with
 * the user's membership when they are in it: `{total, rows, permitted_ids}`,
 * see docs/design/search.md.
 * @param {{name?: string, membership?: "all" | "mine", offset?: number, limit: number}} filter at most 500 at once
 */
export function communitiesList(filter) {
  return invoke("communities_list", { filter });
}

/** One community, `{row: {community, membership}, permitted_ids}`. @param {string} id */
export function communitiesGet(id) {
  return invoke("communities_get", { id });
}

/**
 * A page of the community's feed, newest first: `{rows, viewed_until, next}`.
 * Offline, the kinds this device holds.
 * @param {string} communityId
 * @param {{before?: {at: string, id: string} | null, kinds?: string[], limit?: number}} [filter]
 */
export function communitiesFeedGet(communityId, { before = null, kinds = [], limit = 50 } = {}) {
  return invoke("communities_feed_get", { communityId, filter: { before, kinds, limit } });
}

/**
 * How many of the community's newest items the person has not seen, `{count}`.
 * @param {string} communityId
 */
export function communitiesFeedUnseenCount(communityId) {
  return invoke("communities_feed_unseen_count", { communityId });
}

/**
 * A page of the person's own feed, what others did with what they made.
 * @param {{before?: {at: string, id: string} | null, kinds?: string[], limit?: number}} [filter]
 */
export function personalFeedGet({ before = null, kinds = [], limit = 50 } = {}) {
  return invoke("personal_feed_get", { filter: { before, kinds, limit } });
}

/** How many of the newest items of the person's own feed they have not seen, `{count}`. */
export function personalFeedUnseenCount() {
  return invoke("personal_feed_unseen_count");
}

/**
 * Moves how far the person has seen a feed to the newest item shown: their
 * own, so offline.
 * @param {"community" | "personal"} feed
 * @param {string | null} communityId the community of a community's feed
 * @param {string} viewedUntil
 */
export function feedsViewedUpdate(feed, communityId, viewedUntil) {
  return invoke("feeds_viewed_update", { feed, communityId, viewedUntil });
}

/**
 * A community: its name, who sees it, `public` or `private`, and how
 * others join, `open`, `request` or `invite`.
 * @param {{name: string, visibility: string, join_policy: string}} community
 */
export function communitiesCreate(community) {
  return invoke("communities_create", { new: community });
}

/**
 * Writes the fields given over the community, an admin's: its name, who
 * sees it, `public` or `private`, and how others join, `open`,
 * `request` or `invite`.
 * @param {string} id
 * @param {{name?: string, visibility?: string, join_policy?: string}} fields
 */
export function communitiesUpdate(id, fields) {
  return invoke("communities_update", { id, fields });
}

/**
 * Writes the community's settings, whole: an admin's.
 * @param {string} id
 * @param {Record<string, unknown>} settings
 */
export function communitiesSettingsUpdate(id, settings) {
  return invoke("communities_settings_update", { id, settings });
}

/** @param {string} id */
export function communitiesDelete(id) {
  return invoke("communities_delete", { id });
}

/**
 * Invites the email to the community, an admin's; the server mails it
 * the link.
 * @param {string} communityId
 * @param {string} email
 */
export function invitesCreate(communityId, email) {
  return invoke("invites_create", { communityId, new: { email } });
}

/** The invites to the person's email, each `{invite, community, created_by}`. */
export function invitesList() {
  return invoke("invites_list");
}

/** @param {string} code a link's */
export function invitesGetByCode(code) {
  return invoke("invites_get_by_code", { code });
}

/** Joins the community of the invite a link's code is for. @param {string} code */
export function invitesAcceptByCode(code) {
  return invoke("invites_accept_by_code", { code });
}

/** Joins the invite's community. @param {string} id */
export function invitesAccept(id) {
  return invoke("invites_accept", { id });
}

/** @param {string} id */
export function invitesDecline(id) {
  return invoke("invites_decline", { id });
}

/** Asks to join the community, one whose join policy is `request`. @param {string} communityId */
export function joinRequestsCreate(communityId) {
  return invoke("join_requests_create", { communityId });
}

/** The person's requests waiting. */
export function joinRequestsList() {
  return invoke("join_requests_list");
}

/** @param {string} id one of the person's requests */
export function joinRequestsCancel(id) {
  return invoke("join_requests_cancel", { id });
}

/** The community's requests waiting, each `{request, user}`, an admin's. @param {string} communityId */
export function joinRequestsListOfCommunity(communityId) {
  return invoke("join_requests_list_of_community", { communityId });
}

/** Its person joins. @param {string} id */
export function joinRequestsApprove(id) {
  return invoke("join_requests_approve", { id });
}

/** @param {string} id */
export function joinRequestsDecline(id) {
  return invoke("join_requests_decline", { id });
}

/** @param {string} communityId */
export function membershipsCreate(communityId) {
  return invoke("memberships_create", { communityId });
}

/** @param {string} communityId */
export function membershipsDelete(communityId) {
  return invoke("memberships_delete", { communityId });
}

/** A community's members, `{rows, permitted_ids}`. @param {string} communityId */
export function membershipsList(communityId) {
  return invoke("memberships_list", { communityId });
}

/**
 * @param {string} id
 * @param {string} role
 */
export function membershipsUpdate(id, role) {
  return invoke("memberships_update", { id, role });
}

/** One sync now: the report, or the error as the message. */
export function syncRun() {
  return invoke("sync_run");
}

/**
 * Works offline, or online again, which syncs at once.
 * @param {boolean} offline
 */
export function syncSetOffline(offline) {
  return invoke("sync_set_offline", { offline });
}

/** Whether working offline, what waits, what conflicted, where the pull is. */
export function syncStatus() {
  return invoke("sync_status");
}

/**
 * Every table's mode and owner, `{table, mode, owner}`: what this device
 * holds of it, and who may change its rows offline.
 */
export function syncModesList() {
  return invoke("sync_modes_list");
}

/**
 * Calls back after every sync with `{report, error, online}`.
 * @param {(outcome: unknown) => void} callback
 * @returns {() => void} stops listening
 */
export function onSynced(callback) {
  const stopping = listen("synced", (event) => callback(event.payload));
  return () => {
    stopping.then((stop) => stop());
  };
}

export function conflictsList() {
  return invoke("conflicts_list");
}

export function pendingChangesList() {
  return invoke("pending_changes_list");
}

/** @param {string} id */
export function conflictsReapply(id) {
  return invoke("conflicts_reapply", { id });
}

/**
 * Sends a refused change again as it was.
 * @param {string} id
 */
export function conflictsTryAgain(id) {
  return invoke("conflicts_try_again", { id });
}

/** @param {string} id */
export function conflictsDelete(id) {
  return invoke("conflicts_delete", { id });
}


/**
 * The setup guide at a moment: whether it opens, its steps in order, and
 * the keys of the required steps not done.
 * @typedef {{key: string, required: boolean, scope: "device" | "account", checked: boolean, status: "pending" | "done" | "skipped"}} SetupGuideStep
 * @typedef {{shown: boolean, steps: SetupGuideStep[], required_pending: string[]}} SetupGuide
 * @param {"app_opened" | "signed_in" | "settings_page" | "required_check"} moment
 * @returns {Promise<SetupGuide>}
 */
export function setupGuideGet(moment) {
  return invoke("setup_guide_get", { moment });
}

/**
 * Marks a step done or skipped: of the device, or of the active account.
 * @param {string} key
 * @param {"device" | "account"} scope
 * @param {"done" | "skipped"} status
 */
export function setupGuideStepsUpdate(key, scope, status) {
  return invoke("setup_guide_steps_update", { key, scope, status });
}

/** The app's version, such as `0.1.0`: one for every release. */
export function versionGet() {
  return invoke("version_get");
}

/**
 * Opens a public page, `home`, `terms` or `privacy`, in the system browser, since
 * the app never shows one (../../../../tauri/src/public_pages.rs), in the
 * language the pages show.
 * @param {"home" | "terms" | "privacy"} page
 * @param {string} locale
 */
export function publicPagesOpen(page, locale) {
  return invoke("public_pages_open", { page, locale });
}

/** Mails the signed-in person the code that confirms deleting their account. */
export function accountsDeletionsCodeCreate() {
  return invoke("accounts_deletions_code_create");
}

/**
 * What deleting the signed-in person's account would do to their
 * communities: `{needing_an_admin, deleted_with_account}`.
 * @returns {Promise<{needing_an_admin: {id: string, name: string}[], deleted_with_account: {id: string, name: string}[]}>}
 */
export function accountsDeletionsPreview() {
  return invoke("accounts_deletions_preview");
}

/**
 * Deletes the account with the mailed code, then removes it from this
 * device (../../../../tauri/src/deletions.rs).
 * @param {string | null} code
 */
export function accountsDeletionsCreate(code) {
  return invoke("accounts_deletions_create", { code: code ?? "" });
}

/**
 * A digest's link opens in the browser, never in the app.
 * @param {string} _token
 */
export function accountsUnsubscribesCreate(_token) {
  return Promise.reject(new Error("an email's link is opened in the browser"));
}

// A phone's store (../../../../tauri/src/store_transactions.rs): its
// sheet, then the server records the proof, then the store's
// transaction is finished.

/** The store this app sells through: `app_store`, `play_store`, or `stripe` on the desktop. */
export function accountsStoreGet() {
  return invoke("accounts_store_get");
}

/**
 * The store's sheet for the price: `{purchase}` or `{subscription}` once
 * the server has it, else `{cancelled: true}` or `{pending: true}`.
 * @param {string} priceId
 */
export function accountsStoreTransactionsCreate(priceId) {
  return invoke("accounts_store_transactions_create", { priceId });
}

/** Restore purchases: `{recorded, refused}`. */
export function accountsStoreTransactionsRestore() {
  return invoke("accounts_store_transactions_restore");
}

/** The store's own page of subscriptions. */
export function accountsSubscriptionsManageOpen() {
  return invoke("accounts_subscriptions_manage_open");
}

// Reviews and traces run on the server's machine, against its git
// repositories: these commands ask its API as the signed-in person
// (../../../../tauri/src/app/reviews.rs and traces.rs).

/** @param {string} repoPath */
export function reviewsBranchesList(repoPath) {
  return invoke("reviews_branches_list", { repoPath });
}

/** @param {object} request */
export function reviewsFileChangesList(request) {
  return invoke("reviews_file_changes_list", { request });
}

/** @param {object} request */
export function reviewsFunctionDiffsList(request) {
  return invoke("reviews_function_diffs_list", { request });
}

/** @param {object} request */
export function reviewsFileDiffsList(request) {
  return invoke("reviews_file_diffs_list", { request });
}

/** @param {object} request */
export function tracesTestsList(request) {
  return invoke("traces_tests_list", { request });
}

/** @param {object} request */
export function tracesCallStacksGet(request) {
  return invoke("traces_call_stacks_get", { request });
}

// Sessions run on the server's machine, in its tmux and git worktrees:
// these commands ask its API as the signed-in person
// (../../../../tauri/src/app/sessions.rs).

export function sessionsSettingsGet() {
  return invoke("sessions_settings_get");
}

export function sessionsDirectoriesGet() {
  return invoke("sessions_directories_get");
}

/**
 * @param {{directories: string[]}} request
 */
export function sessionsDirectoriesUpdate(request) {
  return invoke("sessions_directories_update", { request });
}

export function sessionsDefaultPortGet() {
  return invoke("sessions_default_port_get");
}

export function sessionsList() {
  return invoke("sessions_list");
}

/**
 * @param {object} request
 */
export function sessionsCreate(request) {
  return invoke("sessions_create", { request });
}

/**
 * @param {string} name
 */
export function sessionsGet(name) {
  return invoke("sessions_get", { name });
}

/**
 * @param {string} name
 */
export function sessionsDelete(name) {
  return invoke("sessions_delete", { name });
}

/**
 * @param {string} name
 */
export function sessionsChatGet(name) {
  return invoke("sessions_chat_get", { name });
}

/**
 * @param {string} name
 * @param {object} request
 */
export function sessionsPromptsCreate(name, request) {
  return invoke("sessions_prompts_create", { name, request });
}

/**
 * @param {string} name
 * @param {object} request
 */
export function sessionsPromptImagesCreate(name, request) {
  return invoke("sessions_prompt_images_create", { name, request });
}

/**
 * @param {string} name
 */
export function sessionsContinuationsCreate(name) {
  return invoke("sessions_continuations_create", { name });
}

/**
 * @param {string} name
 * @param {object} request
 */
export function sessionsCommitsCreate(name, request) {
  return invoke("sessions_commits_create", { name, request });
}

/**
 * @param {string} name
 * @param {object} request
 */
export function sessionsRebasesCreate(name, request) {
  return invoke("sessions_rebases_create", { name, request });
}

/**
 * @param {string} name
 * @param {object} request
 */
export function sessionsMergesCreate(name, request) {
  return invoke("sessions_merges_create", { name, request });
}

/**
 * @param {string} name
 */
export function sessionsTerminalWindowsCreate(name) {
  return invoke("sessions_terminal_windows_create", { name });
}

/**
 * @param {string} name
 */
export function sessionsBrowserOpen(name) {
  return invoke("sessions_browser_open", { name });
}

/**
 * @param {string} name
 */
export function sessionsArtifactsOpen(name) {
  return invoke("sessions_artifacts_open", { name });
}

/** @param {string} name */
export function sessionsBellGet(name) {
  return invoke("sessions_bell_get", { name });
}

/**
 * @param {string} name
 * @param {boolean} enabled
 */
export function sessionsBellUpdate(name, enabled) {
  return invoke("sessions_bell_update", { name, enabled });
}

/**
 * Calls `callback` with the session's name when the desktop's own session
 * notification is clicked (../../../../tauri/src/app/session_notifications.rs).
 * A push tapped on a phone opens its page through `onPushTapped`.
 * @param {(name: string) => unknown} callback
 */
export async function onSessionNotificationClicked(callback) {
  return listen("session_notification_clicked", (event) => callback(/** @type {string} */ (event.payload)));
}

/**
 * The server's address a link in the app's scheme opened the app with,
 * once, else null (../../../../tauri/src/server_links.rs).
 * @returns {Promise<string | null>}
 */
export function serverLinksTake() {
  return invoke("server_links_take");
}

/**
 * Calls `callback` when a link brings a server's address to take.
 * @param {() => unknown} callback
 */
export function onServerLinkOpened(callback) {
  const stopping = listen("server_link_opened", () => callback());
  return () => {
    stopping.then((stop) => stop());
  };
}

/**
 * @typedef {"no_server" | "starting" | "tailscale_not_installed" | "tailscale_not_up" | "tailscale_serve_failed"} PhoneSignInUnavailable
 * @typedef {{url: string, link: string, qr_code_svg: string} | {reason: PhoneSignInUnavailable}} PhoneSignIn
 */

/**
 * Where a phone signs in to the server this desktop app runs: its tailnet
 * address, the link that opens Arc on the phone and its QR code, or why
 * there is none (../../../../tauri/src/web_server_phone_sign_in.rs).
 * @returns {Promise<PhoneSignIn>}
 */
export function webServerPhoneSignInGet() {
  return invoke("web_server_phone_sign_in_get");
}

/**
 * Calls `callback` once the tailnet address is known, or why there is
 * none, since `tailscale serve` starts after the window. Returns the
 * function that stops listening.
 * @param {() => unknown} callback
 */
export function onWebServerTailnetAddressChanged(callback) {
  const stopping = listen("web_server_tailnet_address_changed", () => callback());
  return () => {
    stopping.then((stop) => stop());
  };
}
