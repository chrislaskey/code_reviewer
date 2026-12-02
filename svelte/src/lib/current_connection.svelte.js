// Whether the pages can reach the server now, `currentConnection.value.online`,
// reactive: always on the web, which is the server; in the app, unless
// working offline or the last sync could not reach the server. Followed
// from the first page on, `currentConnectionFollow()`, as each sync tells.
// See docs/design/sync-modes.md.
import { onSynced, syncStatus } from "./core/index.js";

/** The connection to the server; online until a sync says otherwise. */
export const currentConnection = $state({ value: { online: true } });

let following = false;

/** Follows the connection for as long as the app runs; once is enough. */
export function currentConnectionFollow() {
  if (following) return;
  following = true;
  syncStatus().then(
    (status) => {
      if (status) currentConnection.value = { online: !status.offline };
    },
    () => {},
  );
  onSynced((outcome) => {
    const { online } = /** @type {{online?: boolean}} */ (outcome ?? {});
    if (typeof online === "boolean") currentConnection.value = { online };
  });
}
