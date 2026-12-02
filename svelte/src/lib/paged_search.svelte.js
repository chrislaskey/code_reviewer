// A search the core answers a page at a time, `{total, rows}`, as every
// index's search does, see docs/design/search.md: only the pages of the
// positions shown are asked for, a hole where a page has not come yet.
// A list shows `listed`, the rows up to the first hole, and asks for
// another page with `loadMore`; the files grid asks for the positions on
// screen (docs/design/files-browsing.md). Starting over asks again for
// the pages on screen and replaces them at once; an answer to an older
// start is dropped.
import { searchWaitMs } from "./core/index.js";
import { errorMessageOf } from "./error_message.js";

export const PAGE_SIZE = 200;
/** The most rows one page of any search holds, as core's `helpers::search::MAX_LIMIT`. */
export const MAX_LIMIT = 500;

export class PagedSearch {
  /** @type {number | null} how many match, null until the first answer */
  total = $state(null);
  /** @type {any[]} the rows by position, a hole where one has not come yet */
  rows = $state.raw([]);
  /** The rows up to the first hole, as a list shows them. */
  listed = $derived(rowsBeforeHole(this.rows));
  error = $state("");

  /** @type {(offset: number, limit: number) => Promise<{total: number, rows: any[]}>} */
  #searchPage;
  /** The pages asked for since the search started over. */
  #pagesAsked = new Set();
  /** Counts the times the search started over, so an older answer is dropped. */
  #generation = 0;
  /** @type {ReturnType<typeof setTimeout> | undefined} a search waiting for a pause in typing */
  #waiting;
  /** The positions on screen, which starting over fetches again. */
  #shown = { start: 0, end: PAGE_SIZE };

  /** @param {(offset: number, limit: number) => Promise<{total: number, rows: any[]}>} searchPage */
  constructor(searchPage) {
    this.#searchPage = searchPage;
  }

  /**
   * Starts over from the top once typing pauses, `searchWaitMs`; `before`
   * runs first, as scrolling to the top.
   * @param {() => void} [before]
   */
  startOverAfterPause(before = () => {}) {
    clearTimeout(this.#waiting);
    this.#waiting = setTimeout(() => {
      before();
      this.startOverFromTop();
    }, searchWaitMs);
  }

  /** Forgets a search waiting for a pause, as a page closing does. */
  stopWaiting() {
    clearTimeout(this.#waiting);
  }

  /** Asks for the page after the rows listed, as a list's Load more does. */
  loadMore() {
    this.showPositions(0, this.listed.length + PAGE_SIZE);
  }

  /** Asks again for every page on screen, and shows the answers together. */
  async startOver() {
    this.#generation += 1;
    const asked = this.#generation;
    const pages = pagesOf(this.#shown.start, this.#shown.end);
    this.#pagesAsked = new Set(pages);
    try {
      const answers = await Promise.all(pages.map((page) => this.#searchPage(page * PAGE_SIZE, PAGE_SIZE)));
      if (asked !== this.#generation) return;
      const next = [];
      answers.forEach(({ rows }, index) => place(next, pages[index], rows));
      this.total = answers[answers.length - 1].total;
      this.rows = next;
      this.error = "";
    } catch (problem) {
      if (asked === this.#generation) this.error = errorMessageOf(problem);
    }
  }

  /** Starts over from the first page, as a new search does. */
  startOverFromTop() {
    this.#shown = { start: 0, end: PAGE_SIZE };
    return this.startOver();
  }

  /**
   * Fetches the pages of the positions shown that have not been asked for.
   * @param {number} start
   * @param {number} end
   */
  showPositions(start, end) {
    this.#shown = { start, end };
    for (const page of pagesOf(start, end)) this.#loadPage(page);
  }

  /** @param {number} page */
  async #loadPage(page) {
    if (this.#pagesAsked.has(page)) return;
    this.#pagesAsked.add(page);
    const asked = this.#generation;
    try {
      const { total, rows } = await this.#searchPage(page * PAGE_SIZE, PAGE_SIZE);
      if (asked !== this.#generation) return;
      const next = this.rows.slice();
      place(next, page, rows);
      this.total = total;
      this.rows = next;
    } catch (problem) {
      if (asked !== this.#generation) return;
      this.#pagesAsked.delete(page);
      this.error = errorMessageOf(problem);
    }
  }
}

/**
 * @param {any[]} rows the rows by position, changed in place
 * @param {number} page
 * @param {any[]} found
 */
function place(rows, page, found) {
  found.forEach((row, index) => (rows[page * PAGE_SIZE + index] = row));
}

/** @param {any[]} rows */
function rowsBeforeHole(rows) {
  let count = 0;
  while (count < rows.length && rows[count]) count += 1;
  return rows.slice(0, count);
}

/**
 * @param {number} start
 * @param {number} end
 */
function pagesOf(start, end) {
  const pages = [];
  for (let page = Math.floor(start / PAGE_SIZE); page * PAGE_SIZE < Math.max(end, 1); page += 1) pages.push(page);
  return pages;
}
