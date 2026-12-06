/**
 * Live updates (files design D21): the shell's `StateChange` for a space's collection says
 * something changed; `/changes` says whether the caller can see it, and only then the window
 * lists the folder again.
 */
import { type ModuleContext, ProblemError, type Unsubscribe } from "@stube/sdk";
import { type Changes, type Space, getChanges } from "./api.ts";

const FOLDER_PREFIX = "stube:files:folder:";

/** The collection of the space rooted at `root`, `files/folder:<root uuid>`. */
export const collectionOf = (root: string): string =>
  `files/folder:${root.slice(FOLDER_PREFIX.length)}`;

/**
 * Follows a space from `since` and calls `reload`, which answers the space's state after it, when
 * a page of changes `touches` what the window shows, when the state expired (410) or when the
 * shell asks for a resync. It catches up once on subscribing. One catch-up runs at a time;
 * events meanwhile fold into one more.
 */
export function followSpace(
  ctx: ModuleContext,
  space: Space,
  since: string,
  touches: (changes: Changes) => boolean,
  reload: () => Promise<string>,
  signal: AbortSignal,
): Unsubscribe {
  const collection = collectionOf(space.root);
  let state = since;
  let running = false;
  let queued: "changes" | "reset" | null = null;

  async function catchUp(): Promise<void> {
    try {
      for (;;) {
        const changes = await getChanges(ctx.api, space.id, state, signal);
        // The reload's state covers every later page.
        if (touches(changes)) break;
        state = changes.new_state;
        if (!changes.has_more) return;
      }
    } catch (error) {
      if (
        !(
          error instanceof ProblemError &&
          error.type === "urn:stube:problem:cannot-calculate-changes"
        )
      )
        throw error;
    }
    state = await reload();
  }

  function run(kind: "changes" | "reset"): void {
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
      .catch((error: unknown) => {
        if (!signal.aborted) console.error(error);
      })
      .finally(() => {
        running = false;
        const next = queued;
        queued = null;
        if (next && !signal.aborted) run(next);
      });
  }

  const stop = ctx.events.subscribe([collection], (event) => {
    if (event.kind === "reset") run("reset");
    else {
      const next = event.changed[collection]?.[ctx.session.householdId];
      if (next !== undefined && next !== state) run("changes");
    }
  });
  // Changes between the listing and the subscription sent no event to this window.
  run("changes");
  return stop;
}
