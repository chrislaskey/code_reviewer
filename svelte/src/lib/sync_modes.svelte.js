// Whether a page can change or read a row now: `writableNow(table, row)`
// and `readableNow(table, row)`, from each table's mode and owner as Rust
// declares them (app_core::sync::event_table), the connection and the
// current user. A page shows an action it cannot run now as disabled,
// before the person starts. See docs/design/sync-modes.md. Loaded once,
// `syncModesLoad()`; until then, and on the web, which holds nothing and
// is always online, both answer yes.
import { syncModesList } from "./core/index.js";
import { currentConnection } from "./current_connection.svelte.js";
import { currentUser } from "./current_user.svelte.js";

/**
 * @typedef {{kind: "user", column: string} | {kind: "parent", column: string} | {kind: "communities"} | {kind: "nobody"}} Owner
 * @typedef {{table: string, mode: "offline" | "own" | "online", owner: Owner}} TableMode
 */

const syncModes = $state({ value: /** @type {Record<string, TableMode>} */ ({}) });

let loading = /** @type {Promise<void> | null} */ (null);

/** Asks for the modes once. */
export function syncModesLoad() {
  loading ??= syncModesList().then(
    (list) => {
      syncModes.value = Object.fromEntries(list.map((/** @type {TableMode} */ declared) => [declared.table, declared]));
    },
    () => {
      loading = null;
    },
  );
  return loading;
}

/**
 * Whether the current user owns the row, so may change it offline.
 * @param {Owner} owner
 * @param {Record<string, unknown>} row
 */
function owned(owner, row) {
  switch (owner.kind) {
    case "user":
      return row[owner.column] === currentUser.value?.id;
    case "communities":
      // A device holds only the rows of its user's communities
      return true;
    default:
      return false;
  }
}

/**
 * Whether the person can change the row now, or with no row, create one.
 * @param {string} table
 * @param {Record<string, any>} [row]
 */
export function writableNow(table, row) {
  if (currentConnection.value.online) return true;
  const declared = syncModes.value[table];
  if (!declared) return true;
  if (declared.mode === "online") return false;
  return row === undefined || owned(declared.owner, row);
}

/**
 * Whether the person can read the table's rows now, or the one row.
 * @param {string} table
 * @param {Record<string, any>} [row]
 */
export function readableNow(table, row) {
  if (currentConnection.value.online) return true;
  const declared = syncModes.value[table];
  if (!declared) return true;
  if (declared.mode === "offline") return true;
  if (declared.mode === "own") return row !== undefined && owned(declared.owner, row);
  return false;
}
