// The person's requests to join communities, for the communities pages'
// Ask to join and Cancel request. Only someone with an account on the
// server has requests, so anyone else has none.
import { joinRequestsList } from "../lib/core/index.js";
import { currentUser } from "../lib/current_user.svelte.js";

/** The person's requests waiting, none for a local or trial user. */
export function joinRequestsOfPerson() {
  return currentUser.value?.kind === "full" ? joinRequestsList() : Promise.resolve([]);
}

/**
 * The request waiting to join the community, among the person's.
 * @param {{community_id: string, id: string}[] | undefined} requests
 * @param {string} communityId
 */
export function joinRequestFor(requests, communityId) {
  return requests?.find((request) => request.community_id === communityId) ?? null;
}
