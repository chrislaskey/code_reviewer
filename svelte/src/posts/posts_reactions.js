// A post's reactions as the reactions control draws them, see
// docs/design/reactions.md. Files given as reactions are drawn by the
// files example.
import { postsReactionsCreate, postsReactionsList } from "../lib/core/index.js";
import { currentCommunity } from "../lib/current_community.svelte.js";
import { filesReactionVisuals, filesReactionsListOf } from "../files/files_reactions.js";

/** @typedef {import("../lib/reactions/reactions.js").ReactionVisual} ReactionVisual */
/** @typedef {{emoji: string | null, file_id: string | null}} ReactionGiven */
/** @typedef {ReactionGiven & {count: number, mine: string | null}} ReactionCount */

/**
 * Each reaction counted, drawn, for every post at once.
 * @param {ReactionCount[][]} countsOfPosts
 * @returns {Promise<import("../lib/reactions/reactions.js").ReactionCounted[][]>}
 */
export async function postsReactionsCountedOf(countsOfPosts) {
  const visualOf = await visualsOf(countsOfPosts.flat());
  return countsOfPosts.map((counts) =>
    counts.map(({ count, mine, ...given }) => ({ visual: visualOf(given), count, mine })));
}

/**
 * The post's reactions, counted and each with who gave it, drawn, and
 * which the person may take back.
 * @param {string} postId
 */
export async function postsReactionsShown(postId) {
  const { counts, rows, permitted_ids } = await postsReactionsList(postId);
  const visualOf = await visualsOf([...counts, ...rows.map(/** @param {any} row */ (row) => row.reaction)]);
  return {
    counts: counts.map(/** @param {ReactionCount} counted */ ({ count, mine, ...given }) =>
      ({ visual: visualOf(given), count, mine })),
    rows: rows.map(/** @param {any} row */ ({ reaction, user }) => ({
      id: reaction.id,
      name: user?.name ?? "",
      insertedAt: reaction.inserted_at,
      visual: visualOf(reaction),
    })),
    permittedIds: permitted_ids,
  };
}

/**
 * Gives the reaction to the post in the community, see
 * `postsReactionsCommunity`.
 * @param {string} postId
 * @param {{id: string}} community
 * @param {ReactionVisual} visual
 */
export function postsReactionsGive(postId, community, visual) {
  const reaction = visual.fileId ? { file: visual.fileId } : { emoji: visual.emoji ?? "" };
  return postsReactionsCreate(postId, community.id, reaction);
}

/**
 * The community a reaction to the post is given in: the current one
 * when the post is in it, else its first; none for a post in none.
 * @template {{id: string}} Community
 * @param {Community[]} communities the post's
 * @returns {Community | undefined}
 */
export function postsReactionsCommunity(communities) {
  return communities.find((community) => community.id === currentCommunity.value?.id) ?? communities[0];
}

/**
 * What the reactions control offers in the community: its emojis, every
 * one when null, and its files.
 * @param {{id: string, settings?: Record<string, any>} | undefined} community
 */
export function postsReactionsAllowed(community) {
  const settings = community?.settings ?? {};
  return {
    emojis: /** @type {string[] | null} */ (settings.reactions_emojis ?? null),
    customList: filesReactionsListOf(settings.reactions_file_ids ?? []),
  };
}

/**
 * Draws each reaction given, asking the files example for the files.
 * @param {ReactionGiven[]} given
 * @returns {Promise<(given: ReactionGiven) => ReactionVisual>}
 */
async function visualsOf(given) {
  const fileIds = given.flatMap(({ file_id }) => (file_id ? [file_id] : []));
  const files = fileIds.length ? await filesReactionVisuals(fileIds) : new Map();
  return ({ emoji, file_id }) =>
    file_id ? (files.get(file_id) ?? { fileId: file_id, label: "" }) : { emoji: emoji ?? "", label: emoji ?? "" };
}
