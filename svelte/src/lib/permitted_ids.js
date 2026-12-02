// Whether the person may take an action on a row: a list or a get
// answers `permitted_ids` beside its rows, the ids of those the person
// may `update` or `delete`, worked out in Rust. A page asks this, never
// who owns the row, see docs/design/permissions.md.

/**
 * @param {Record<string, string[]> | undefined} permittedIds
 * @param {string} action
 * @param {string} id
 */
export function permits(permittedIds, action, id) {
  return permittedIds?.[action]?.includes(id) ?? false;
}
