// The shapes the reactions control draws, and what a page with reactions
// shares, see docs/design/reactions.md.
import { currentCommunity } from "../current_community.svelte.js";

/**
 * One reaction as drawn: an emoji, or a file, shown as its image at
 * `imageUrl` when it is one.
 * @typedef {{emoji?: string, fileId?: string, imageUrl?: string, label: string}} ReactionVisual
 */

/**
 * One reaction given, how many gave it, and the person's own row of it,
 * for taking it back, as Rust counts them.
 * @typedef {{visual: ReactionVisual, count: number, mine: string | null}} ReactionCounted
 */

/**
 * One person's reaction, for "who reacted".
 * @typedef {{id: string, name: string, insertedAt: string, visual: ReactionVisual}} Reaction
 */

/**
 * The reactions beside the emojis, such as a community's files, whose
 * names contain `name`, a page at a time.
 * @typedef {(name: string, offset: number, limit: number) => Promise<{total: number, rows: ReactionVisual[]}>} ReactionsCustomList
 */

/**
 * The key two of the same reaction share, to count them.
 * @param {ReactionVisual} visual
 */
export function reactionsKey(visual) {
  return visual.fileId ? `file:${visual.fileId}` : `emoji:${visual.emoji}`;
}

/**
 * The community a reaction to a resource is given in: the current one
 * when the resource is in it, else its first; none for one in none.
 * @template {{id: string}} Community
 * @param {Community[]} communities the resource's
 * @returns {Community | undefined}
 */
export function reactionsCommunity(communities) {
  return communities.find((community) => community.id === currentCommunity.value?.id) ?? communities[0];
}

/**
 * The reaction as a create sends it: `{emoji}` or `{file}`.
 * @param {ReactionVisual} visual
 * @returns {{emoji: string} | {file: string}}
 */
export function reactionsGiven(visual) {
  return visual.fileId ? { file: visual.fileId } : { emoji: visual.emoji ?? "" };
}
