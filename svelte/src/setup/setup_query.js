// The setup guide's query, shared by its pages: the moment it was opened
// at, `from`, and where it goes when it ends, `return_to`, a path of the
// app's own, else Home. See docs/design/setup-guide.md.
import { homeUrl } from "../lib/routes.js";

const MOMENTS = ["app_opened", "signed_in", "settings_page"];

/**
 * The current address's setup guide query, with the moment to ask the
 * guide at: `from`, else a check of the required steps.
 * @returns {{from?: "app_opened" | "signed_in" | "settings_page", returnTo: string, moment: "app_opened" | "signed_in" | "settings_page" | "required_check"}}
 */
export function setupQueryRead() {
  const query = new URLSearchParams(window.location.search);
  const fromValue = query.get("from") ?? "";
  const from = MOMENTS.includes(fromValue) ? /** @type {"app_opened" | "signed_in" | "settings_page"} */ (fromValue) : undefined;
  const returnToValue = query.get("return_to") ?? "";
  const returnTo = returnToValue.startsWith("/") && !returnToValue.startsWith("//") ? returnToValue : homeUrl();
  return { from, returnTo, moment: from ?? "required_check" };
}
