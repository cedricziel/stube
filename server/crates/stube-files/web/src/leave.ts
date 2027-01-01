/** Text that is not saved yet holds the page it belongs to (spec `files-notes`, "Leaving"). */
import type { ModuleContext, Route, Unsubscribe } from "@stube/sdk";

/** True at once when nothing is unsaved; otherwise whether the page may go. */
export type MayLeave = true | Promise<boolean>;

/** A component whose page may hold unsaved text. */
export interface Leaving {
  mayLeave(): MayLeave;
}

export const addressOf = ({ path, query }: Route): string =>
  query.size ? `${path}?${query.toString()}` : path;

/** Takes each new route once the page it replaces may go; otherwise the address goes back. */
export function followRoutes(
  ctx: ModuleContext,
  current: () => Route,
  mayLeave: (next: Route) => MayLeave,
  take: (next: Route) => void,
): Unsubscribe {
  let newest: Route | undefined;
  return ctx.onRouteChange((next) => {
    newest = next;
    const may = mayLeave(next);
    if (may === true) {
      take(next);
      return;
    }
    void may.then((yes) => {
      if (newest !== next || ctx.signal.aborted) return;
      if (yes) take(next);
      else ctx.navigate(addressOf(current()));
    });
  });
}

/**
 * The answer to a window that wants to close. Hub closes it by itself after five seconds without
 * one, so a slow save says no first and closes the window when it is done.
 */
export function inTime(
  ctx: ModuleContext,
  may: Promise<boolean>,
): Promise<boolean> {
  let late = false;
  const wait = new Promise<boolean>((resolve) =>
    setTimeout(() => {
      late = true;
      resolve(false);
    }, 4000),
  );
  return Promise.race([
    may.then((yes) => {
      if (yes && late) ctx.window.close();
      return yes;
    }),
    wait,
  ]);
}
