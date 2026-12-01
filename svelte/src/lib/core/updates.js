// The web's stream of updates, `GET /api/users/current/updates`: each one
// says something the person sees changed, so every `onSynced` callback
// reads again, as a sync does in the app. A burst is one call. The stream
// is open while someone is signed in, a callback listens and the tab is
// shown; a tab hidden closes it, so an idle tab keeps no server awake.
// Opening again after a close or a lost connection calls back once, for
// what was missed. See docs/design/updates.md.

const PATH = "/api/users/current/updates";
/** How long a burst of updates is gathered into one call. */
const GATHER_MS = 300;
/** The waits before opening again a stream the server refused, longest last. */
const RETRY_MS = [5_000, 30_000, 300_000];

/** @type {Set<(outcome: unknown) => void>} */
const callbacks = new Set();
let signedIn = false;
/** @type {EventSource | null} */
let source = null;
let missed = false;
let retries = 0;
/** @type {ReturnType<typeof setTimeout> | undefined} */
let gathering;
/** @type {ReturnType<typeof setTimeout> | undefined} */
let retrying;

if (typeof document !== "undefined") {
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden") close();
    else open();
  });
}

/**
 * Calls back after every update, until stopped.
 * @param {(outcome: unknown) => void} callback
 * @returns {() => void} stops listening
 */
export function updatesListen(callback) {
  callbacks.add(callback);
  open();
  return () => {
    callbacks.delete(callback);
    if (callbacks.size === 0) close();
  };
}

/**
 * Whether someone is signed in, as the server last said: the stream is
 * open only then.
 * @param {boolean} now
 */
export function updatesSignedIn(now) {
  signedIn = now;
  if (now) open();
  else close();
}

function open() {
  if (source || !signedIn || callbacks.size === 0) return;
  if (typeof EventSource === "undefined" || document.visibilityState === "hidden") return;
  clearTimeout(retrying);
  const opened = new EventSource(PATH);
  source = opened;
  opened.onopen = () => {
    retries = 0;
    if (missed) changed();
    missed = false;
  };
  opened.onmessage = () => changed();
  opened.onerror = () => {
    missed = true;
    // A lost connection is opened again by the browser; a refused one is not
    if (opened.readyState !== EventSource.CLOSED || source !== opened) return;
    source = null;
    const wait = RETRY_MS[Math.min(retries, RETRY_MS.length - 1)];
    retries += 1;
    retrying = setTimeout(open, wait);
  };
}

function close() {
  clearTimeout(retrying);
  if (!source) return;
  source.close();
  source = null;
  missed = true;
}

function changed() {
  clearTimeout(gathering);
  gathering = setTimeout(() => {
    for (const callback of callbacks) callback({ online: true });
  }, GATHER_MS);
}
