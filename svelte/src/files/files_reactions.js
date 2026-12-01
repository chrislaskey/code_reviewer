// Files as reactions, for the reactions control's picker, see
// docs/design/reactions.md.
import { t } from "ttag";
import { filesContentUrl, filesGet, filesList } from "../lib/core/index.js";

const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/**
 * The files whose names contain `name`, a page at a time, as reactions.
 * @type {import("../lib/reactions/reactions.js").ReactionsCustomList}
 */
export async function filesReactionsList(name, offset, limit) {
  const { total, rows } = await filesList({ name, offset, limit });
  return { total, rows: rows.map(filesReactionVisual) };
}

/**
 * The files given as reactions, drawn, by id: a file the person no
 * longer sees is a plain file.
 * @param {string[]} fileIds
 * @returns {Promise<Map<string, import("../lib/reactions/reactions.js").ReactionVisual>>}
 */
export async function filesReactionVisuals(fileIds) {
  const visuals = await Promise.all([...new Set(fileIds)].map((fileId) =>
    filesGet(fileId).then(({ row }) => filesReactionVisual(row), () => ({ fileId, label: t`A file` }))));
  return new Map(visuals.map((visual) => [visual.fileId ?? "", visual]));
}

/**
 * A file as a reaction: its emoji when it is a text file of one emoji,
 * its image when it is one.
 * @param {{file: {id: string, name: string, content?: string | null}, shown_as: string}} listed
 * @returns {import("../lib/reactions/reactions.js").ReactionVisual}
 */
function filesReactionVisual({ file, shown_as }) {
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
