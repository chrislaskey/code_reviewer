// How each kind of feed item reads, and where what it is about links: a
// kind an app adds to a feed (core/src/app/feeds_kinds.rs) is added here
// too. Called as the page draws, so each sentence is in the page's
// language. See docs/design/feeds.md.
import { t } from "ttag";

/** The feeds are shown: false for an app with no kinds of item, so it
 * has no feed icon in the header nor Feed button on a community's page. */
export const FEEDS_ENABLED = false;

/**
 * @typedef {{kind: string, id: string, label: string | null}} FeedAbout
 * @typedef {{kind: string, id: string, at: string, community_id: string, community_name: string | null, user: {name: string, avatar_url?: string | null} | null, about: FeedAbout | null, fields: Record<string, any>, grouped?: FeedItem[], others_count: number, unseen: boolean}} FeedItem
 */

/**
 * The item as a sentence: who did what, about what.
 * @param {FeedItem} item
 * @returns {string}
 */
export function feedsItemSentence(item) {
  const name = item.user?.name ?? t`Someone`;
  return t`${name} did something new`;
}

/**
 * The page of what the item is about, if it has one.
 * @param {FeedAbout | null} _about
 * @returns {string | undefined}
 */
export function feedsAboutUrl(_about) {
  return undefined;
}

