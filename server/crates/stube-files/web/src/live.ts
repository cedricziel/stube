/**
 * Live updates (files design D21): the shell's `StateChange` for a space's collection says
 * something changed; `/changes` says what of it the caller can see, and the window updates those
 * rows.
 */
import { type ModuleContext, ProblemError } from "@stube/sdk";
import { type Changes, type Space, getChanges } from "./api.ts";

const POLL_MS = 10_000;
const FOLDER_PREFIX = "stube:files:folder:";

/** The collection of the space rooted at `root`, `files/folder:<root uuid>`. */
export const collectionOf = (root: string): string =>
  `files/folder:${root.slice(FOLDER_PREFIX.length)}`;

export interface Following {
  stop(): void;
  /** Looks for changes now, such as after an upload of this window. */
  check(): void;
}

/**
 * Follows a space from `since` and gives each page of changes to `update`, which brings the window
 * in line with it. Calls `reload`, which answers the space's state after it, when `update` answers
 * false, when the state expired (410), access ended (403, 404 or 401) or when the shell asks for a
 * resync. It catches up once on subscribing. One catch-up runs at a time;
 * events meanwhile fold into one more. A failed catch-up is tried again after `retryDelay`, so the
 * listing recovers without waiting for another change.
 */
export function followSpace(
  ctx: ModuleContext,
  space: Space,
  since: string,
  update: (changes: Changes) => Promise<boolean>,
  reload: () => Promise<string>,
  signal: AbortSignal,
  retryDelay: (failures: number) => number = (n) =>
    Math.min(60_000, 2000 * 2 ** (n - 1)),
): Following {
  if (signal.aborted)
    return { stop: () => undefined, check: () => undefined };
  const collection = collectionOf(space.root);
  let state = since;
  let running = false;
  let queued: "changes" | "reset" | null = null;
  let failures = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;
  let pending: "changes" | "reset" = "changes";

  // The shell does not deliver collection events yet. Use the same
  // authorized catch-up for a visible tab and for a returning one.
  function visibilityChanged(): void {
    clearTimeout(timer);
    if (!document.hidden && !running) run(pending);
  }

  async function catchUp(): Promise<void> {
    try {
      for (;;) {
        const changes = await getChanges(ctx.api, space.id, state, signal);
        // The reload's state covers every later page.
        if (!(await update(changes))) break;
        state = changes.new_state;
        if (!changes.has_more) return;
      }
    } catch (error) {
      if (!(
        error instanceof ProblemError &&
        (error.type === "urn:stube:problem:cannot-calculate-changes" ||
          error.status === 403 ||
          error.status === 401 ||
          error.status === 404)
      ))
        throw error;
    }
    state = await reload();
  }

  function run(kind: "changes" | "reset"): void {
    if (stopped || signal.aborted) return;
    clearTimeout(timer);
    if (running) {
      if (queued !== "reset") queued = kind;
      return;
    }
    running = true;
    (kind === "reset"
      ? reload().then((next) => {
          state = next;
        })
      : catchUp()
    )
      .then(
        () => {
          failures = 0;
          pending = "changes";
        },
        (error: unknown) => {
          if (signal.aborted) return;
          console.error(error);
          failures += 1;
          pending = kind;
        },
      )
      .finally(() => {
        running = false;
        const next = queued;
        queued = null;
        if (stopped || signal.aborted) return;
        if (next) run(next);
        else if (!document.hidden) {
          timer = setTimeout(
            () => {
              run(pending);
            },
            failures ? retryDelay(failures) : POLL_MS,
          );
        }
      });
  }

  const stop = ctx.events.subscribe([collection], (event) => {
    if (event.kind === "reset") run("reset");
    else {
      const next = event.changed[collection]?.[ctx.session.householdId];
      if (next !== undefined && next !== state) run("changes");
    }
  });
  function close(): void {
    if (stopped) return;
    stopped = true;
    clearTimeout(timer);
    document.removeEventListener("visibilitychange", visibilityChanged);
    signal.removeEventListener("abort", close);
    stop();
  }
  document.addEventListener("visibilitychange", visibilityChanged);
  signal.addEventListener("abort", close, { once: true });
  // Changes between the listing and the subscription sent no event to this window.
  run("changes");
  return {
    stop: close,
    check: () => {
      run("changes");
    },
  };
}
