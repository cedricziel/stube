/**
 * Keeps what open Photos windows show up to date: each registered check runs when the page comes
 * to the front and, while it is visible, about every `every` milliseconds. One queue for the
 * module, so two windows never ask at the same time. A check answers `false`, or throws, when it
 * failed; the next one then waits twice as long, up to `MAX_WAIT_MS`. A computer that wakes up shows
 * the page before it has a connection, so a first failure on coming back is tried again after
 * `RETURN_RETRY_MS`, and every check runs once the browser says it is online.
 *
 * A check is told whether the page just came back, where it may read more than on a timed run.
 */

/** An open album: what others add to it is what somebody may be waiting for. */
export const ALBUM_MS = 30_000;
/** The timeline and the album lists. */
export const LIST_MS = 60_000;
const MAX_WAIT_MS = 300_000;
const RETURN_RETRY_MS = 5_000;

type Check = (returned: boolean) => Promise<boolean>;

interface Entry {
  readonly check: Check;
  readonly every: number;
  due: number;
  failures: number;
  /** Queued or running: a second run is never started behind it. */
  busy: boolean;
  returned: boolean;
  /** The page came back while a check ran, which may have read before the change. */
  again: boolean;
}

const entries = new Set<Entry>();
let queue: Promise<void> | null = null;
let timer: ReturnType<typeof setTimeout> | undefined;

const visible = (): boolean => document.visibilityState === "visible";

function schedule(): void {
  clearTimeout(timer);
  const waiting = [...entries].filter((entry) => !entry.busy);
  if (waiting.length === 0 || !visible()) return;
  const due = Math.min(...waiting.map((entry) => entry.due));
  timer = setTimeout(
    () => {
      for (const entry of entries)
        if (entry.due <= Date.now()) run(entry, false);
      schedule();
    },
    Math.max(0, due - Date.now()),
  );
}

async function settle(entry: Entry): Promise<void> {
  let ok: boolean;
  try {
    ok =
      !entries.has(entry) || !visible() || (await entry.check(entry.returned));
  } catch {
    ok = false;
  }
  entry.failures = ok ? 0 : entry.failures + 1;
  entry.due =
    Date.now() +
    (entry.returned && entry.failures === 1
      ? RETURN_RETRY_MS
      : Math.min(MAX_WAIT_MS, entry.every * 2 ** entry.failures));
  entry.busy = false;
  if (entry.again && ok && entries.has(entry)) run(entry, true);
  entry.again = false;
  schedule();
}

function run(entry: Entry, returned: boolean): void {
  if (entry.busy) return;
  entry.busy = true;
  entry.returned = returned;
  // With nothing ahead of it, a check starts in this turn.
  const next: Promise<void> = queue
    ? queue.then(() => settle(entry))
    : settle(entry);
  queue = next;
  void next.then(() => {
    if (queue === next) queue = null;
  });
}

function back(): void {
  if (!visible()) {
    clearTimeout(timer);
    return;
  }
  // A check that is backing off keeps waiting.
  for (const entry of entries)
    if (entry.failures === 0 || entry.due <= Date.now()) {
      if (entry.busy) entry.again = true;
      else run(entry, true);
    }
  schedule();
}

function online(): void {
  for (const entry of entries) entry.failures = 0;
  back();
}

/** Registers a check; the answer takes it away again. */
export function keepFresh(check: Check, every: number): () => void {
  // Started a little early, by chance, so that several tabs do not ask together.
  const entry: Entry = {
    check,
    every,
    due: Date.now() + every * (1 - 0.2 * Math.random()),
    failures: 0,
    busy: false,
    returned: false,
    again: false,
  };
  if (entries.size === 0) {
    window.addEventListener("focus", back);
    window.addEventListener("online", online);
    document.addEventListener("visibilitychange", back);
  }
  entries.add(entry);
  schedule();
  return () => {
    entries.delete(entry);
    if (entries.size > 0) return;
    clearTimeout(timer);
    window.removeEventListener("focus", back);
    window.removeEventListener("online", online);
    document.removeEventListener("visibilitychange", back);
    queue = null;
  };
}
