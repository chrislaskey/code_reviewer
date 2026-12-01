// The ops app's API on the web server, under /api/ops, for staff; to
// anyone else it is a 404. The browser sends the session cookie itself.

/**
 * @typedef {{id: string, user_id: string, email: string, reason: string, notes: string | null, source: string, created_by_id: string | null, ended_at: string | null, ended_by_id: string | null, end_notes: string | null, account_deleted_at: string | null, account_deleted_by_id: string | null, inserted_at: string}} Suspension
 * @typedef {{id: string, kind: string, channel: string, recipient: string | null, user_id: string | null, actor_id: string | null, subject_id: string | null, outcome: string, inserted_at: string}} Notification
 */

/** The reasons a suspension gives, as `accounts_suspensions::REASONS`. */
export const SUSPENSION_REASONS = ["flooding", "spam", "harassment", "other"];

/**
 * The answer's JSON, or its error as a thrown Error.
 * @param {Response} response
 */
async function answerOf(response) {
  if (response.status === 404)
    throw new Error("Log in again as staff to use ops");
  if (!response.ok) {
    const body = await response.json().catch(() => ({}));
    throw new Error(body.error ?? `${response.status} ${response.statusText}`);
  }
  return response.json();
}

/**
 * @param {string} path
 * @param {unknown} body
 */
function post(path, body) {
  return fetch(path, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  }).then(answerOf);
}

/**
 * The signed-in person's staff row.
 * @returns {Promise<{user_id: string, permissions: string[]}>}
 */
export async function opsCurrentStaffGet() {
  return answerOf(await fetch("/api/ops/current-staff"));
}

/**
 * The suspensions, newest first, of the email or of everyone.
 * @param {string} email
 * @returns {Promise<Suspension[]>}
 */
export async function opsSuspensionsList(email) {
  const query = email ? `?${new URLSearchParams({ email })}` : "";
  return answerOf(await fetch(`/api/ops/suspensions${query}`));
}

/**
 * Suspends the account with the email.
 * @param {{email: string, reason: string, notes: string}} suspension
 * @returns {Promise<Suspension>}
 */
export function opsSuspensionsCreate(suspension) {
  return post("/api/ops/suspensions", suspension);
}

/**
 * Ends the live suspension of the account with the email.
 * @param {{email: string, notes: string}} end
 * @returns {Promise<Suspension>}
 */
export function opsSuspensionsEnd(end) {
  return post("/api/ops/suspensions/end", end);
}

/**
 * Deletes the suspended account with the email and blocks the email,
 * until the suspension ends.
 * @param {string} email
 * @returns {Promise<Suspension>}
 */
export function opsSuspensionsDeleteAccountAndBlockEmail(email) {
  return post("/api/ops/suspensions/delete-account-and-block-email", { email });
}

/**
 * The notifications log, newest first, to the address or to everyone.
 * @param {string} recipient
 * @returns {Promise<Notification[]>}
 */
export async function opsNotificationsList(recipient) {
  const query = recipient ? `?${new URLSearchParams({ recipient })}` : "";
  return answerOf(await fetch(`/api/ops/notifications${query}`));
}
