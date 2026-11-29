// What a page shows, asked of app_core when the page opens: its value,
// or the message of the error it met, and whether it is still loading.
// With `reloadOnSync`, asked again after every sync, so the page shows
// what another device changed. With `table`, a table the device may not
// hold, such as an online one, it is not asked while it cannot be read
// (`readableNow`), `needsConnection` says so, and it is asked once the
// connection is back. Call it in a component's <script>, as it listens
// for syncs for as long as the component is shown.
import { onSynced } from "./core/index.js";
import { currentConnection } from "./current_connection.svelte.js";
import { errorMessageOf } from "./error_message.js";
import { readableNow } from "./sync_modes.svelte.js";

/**
 * @template T
 * @typedef {{readonly value: T | undefined, readonly error: string, readonly loading: boolean, readonly needsConnection: boolean, reload: () => Promise<void>}} Loaded
 */

/**
 * @template T
 * @param {() => Promise<T>} load
 * @param {{reloadOnSync?: boolean, table?: string}} [options]
 * @returns {Loaded<T>}
 */
export function loaded(load, { reloadOnSync = false, table } = {}) {
  let value = $state(/** @type {T | undefined} */ (undefined));
  let error = $state("");
  let loading = $state(true);
  let needsConnection = $state(false);

  async function reload() {
    if (table && !readableNow(table)) {
      needsConnection = true;
      loading = false;
      return;
    }
    needsConnection = false;
    try {
      value = await load();
      error = "";
    } catch (problem) {
      error = errorMessageOf(problem);
    } finally {
      loading = false;
    }
  }

  if (reloadOnSync) $effect(() => onSynced(reload));
  if (table)
    $effect(() => {
      if (currentConnection.value.online && needsConnection) reload();
    });
  reload();

  return {
    get value() {
      return value;
    },
    get error() {
      return error;
    },
    get loading() {
      return loading;
    },
    get needsConnection() {
      return needsConnection;
    },
    reload,
  };
}
