// The ops app's paths, the one module that spells them out, and the URLs
// built from them. Each path is a page of its own, see main.js.

export const OPS_HOME_PATH = "/ops";
export const OPS_SUSPENSIONS_INDEX_PATH = "/ops/suspensions";
export const OPS_SUSPENSIONS_NEW_PATH = "/ops/suspensions/new";
export const OPS_NOTIFICATIONS_INDEX_PATH = "/ops/notifications";

/**
 * A path with its query, leaving out empty values.
 * @param {string} path
 * @param {Record<string, string | undefined>} query
 */
function withQuery(path, query) {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(query))
    if (value) search.set(key, value);
  const text = search.toString();
  return text ? `${path}?${text}` : path;
}

export function opsHomeUrl() {
  return OPS_HOME_PATH;
}

/** @param {string} [email] the suspensions of this address only */
export function opsSuspensionsIndexUrl(email) {
  return withQuery(OPS_SUSPENSIONS_INDEX_PATH, { email });
}

/** @param {string} [email] filled in on the form */
export function opsSuspensionsNewUrl(email) {
  return withQuery(OPS_SUSPENSIONS_NEW_PATH, { email });
}

/** @param {string} [recipient] the notifications to this address only */
export function opsNotificationsIndexUrl(recipient) {
  return withQuery(OPS_NOTIFICATIONS_INDEX_PATH, { recipient });
}

/**
 * A value of the page's query, or "".
 * @param {string} key
 */
export function queryValue(key) {
  return new URLSearchParams(window.location.search).get(key) ?? "";
}
