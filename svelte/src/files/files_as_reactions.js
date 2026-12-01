// Reactions drawn for the reactions control, with files given as
// reactions: any page with reactions, a post's or a file's, draws them
// here, see docs/design/reactions.md.
import { t } from "ttag";
import { filesContentUrl, filesGet } from "../lib/core/index.js";

/** @typedef {import("../lib/reactions/reactions.js").ReactionVisual} ReactionVisual */
/** @typedef {import("../lib/reactions/reactions.js").ReactionCounted} ReactionCounted */
/** @typedef {{emoji: string | null, file_id?: string | null, reaction_file_id?: string | null}} ReactionGiven */
/** @typedef {{emoji: string | null, file_id: string | null, count: number, mine: string | null}} ReactionCount */

const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/**
 * What the reactions control offers in the community: its emojis, every
 * one when null, and its files.
 * @param {{id: string, settings?: Record<string, any>} | undefined} community
 */
export function filesAsReactionsOffered(community) {
  const settings = community?.settings ?? {};
  return {
    emojis: /** @type {string[] | null} */ (settings.reactions_emojis ?? null),
    customList: filesAsReactionsSearch(settings.reactions_file_ids ?? []),
  };
}

/**
 * A list of reactions, counted and each with who gave it, as Rust
 * answers it, drawn.
 * @param {{counts: ReactionCount[], rows: {reaction: any, user: {name: string} | null}[], permitted_ids: Record<string, string[]>}} listed
 */
export async function filesAsReactionsShown({ counts, rows, permitted_ids }) {
  const visualOf = await visualsOf([...counts, ...rows.map(({ reaction }) => reaction)]);
  return {
    counts: counted(counts, visualOf),
    rows: rows.map(({ reaction, user }) => ({
      id: reaction.id,
      name: user?.name ?? "",
      insertedAt: reaction.inserted_at,
      visual: visualOf(reaction),
    })),
    permittedIds: permitted_ids,
  };
}

/**
 * The counts of many resources at once, drawn, as a list shows them.
 * @param {ReactionCount[][]} countsOfMany
 * @returns {Promise<ReactionCounted[][]>}
 */
export async function filesAsReactionsCountedOf(countsOfMany) {
  const visualOf = await visualsOf(countsOfMany.flat());
  return countsOfMany.map((counts) => counted(counts, visualOf));
}

/**
 * @param {ReactionCount[]} counts
 * @param {(given: ReactionGiven) => ReactionVisual} visualOf
 * @returns {ReactionCounted[]}
 */
function counted(counts, visualOf) {
  return counts.map(({ count, mine, ...given }) => ({ visual: visualOf(given), count, mine }));
}

/**
 * Draws each reaction given, an emoji or a file: a count names the file
 * `file_id`, a row of a post's `file_id` and of a file's
 * `reaction_file_id`, the reacted file being its `file_id`.
 * @param {ReactionGiven[]} given
 * @returns {Promise<(given: ReactionGiven) => ReactionVisual>}
 */
async function visualsOf(given) {
  const fileIds = given.flatMap((reaction) => {
    const fileId = reactionFileId(reaction);
    return fileId ? [fileId] : [];
  });
  const files = fileIds.length ? await filesAsReactionVisuals(fileIds) : new Map();
  return (reaction) => {
    const fileId = reactionFileId(reaction);
    const emoji = reaction.emoji ?? "";
    return fileId ? (files.get(fileId) ?? { fileId, label: t`A file` }) : { emoji, label: emoji };
  };
}

/** @param {ReactionGiven} reaction */
function reactionFileId(reaction) {
  return "reaction_file_id" in reaction ? reaction.reaction_file_id : reaction.file_id;
}

/**
 * The files a community gives as reactions, as the picker searches them:
 * those whose names contain `name`, a page at a time.
 * @param {string[]} fileIds the community's `reactions_file_ids`
 * @returns {import("../lib/reactions/reactions.js").ReactionsCustomList}
 */
export function filesAsReactionsSearch(fileIds) {
  return async (name, offset, limit) => {
    const visuals = await filesAsReactionVisuals(fileIds);
    const query = name.toLocaleLowerCase();
    const matching = [...visuals.values()].filter((visual) => visual.label.toLocaleLowerCase().includes(query));
    return { total: matching.length, rows: matching.slice(offset, offset + limit) };
  };
}

/**
 * The files given as reactions, drawn, by id: a file the person no
 * longer sees is a plain file.
 * @param {string[]} fileIds
 * @returns {Promise<Map<string, ReactionVisual>>}
 */
export async function filesAsReactionVisuals(fileIds) {
  const visuals = await Promise.all([...new Set(fileIds)].map((fileId) =>
    filesGet(fileId).then(fileVisual, () => ({ fileId, label: t`A file` }))));
  return new Map(visuals.map((visual) => [visual.fileId ?? "", visual]));
}

/**
 * A file as a reaction: its emoji when it is a text file of one emoji,
 * its image when it is one.
 * @param {{file: {id: string, name: string, content?: string | null}, shown_as: string}} listed
 * @returns {ReactionVisual}
 */
function fileVisual({ file, shown_as }) {
  const content = file.content?.trim();
  const isOneEmoji = shown_as === "text" && content
    && /\p{Extended_Pictographic}|\p{Regional_Indicator}|⃣/u.test(content)
    && [...segmenter.segment(content)].length === 1;
  return {
    emoji: isOneEmoji ? content : undefined,
    fileId: file.id,
    imageUrl: shown_as === "image" ? filesContentUrl(file.id) : undefined,
    label: file.name,
  };
}
