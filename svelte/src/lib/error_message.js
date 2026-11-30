// The message a page shows for what a call threw.

/**
 * The message to show for what a call threw: an Error's message, so the
 * web and the app read the same.
 * @param {unknown} problem
 */
export function errorMessageOf(problem) {
  return problem instanceof Error ? problem.message : String(problem);
}

/**
 * The feature or the limit a call was refused for want of, so the page
 * offers what gives it, see docs/design/entitlements.md; null for any
 * other error.
 * @param {unknown} problem
 * @returns {string | null}
 */
export function entitlementNeededOf(problem) {
  if (!(problem instanceof Error)) return null;
  const { code, entitlement } = /** @type {Error & {code?: string, entitlement?: string}} */ (problem);
  return code === "needs_entitlement" && entitlement ? entitlement : null;
}
