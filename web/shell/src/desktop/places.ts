/**
 * Where each app's window was when it closed, kept on this device for the person. Losing it
 * only means a window opens at its usual place, so storage that fails is not an error.
 */
import type { Rect } from "../wm/index.ts";

export interface Places {
  get(app: string): Rect | undefined;
  set(app: string, rect: Rect): void;
}

const key = (account: string, app: string): string =>
  `stube-window-place:v1:${account}:${app}`;

export function places(
  storage: Pick<Storage, "getItem" | "setItem">,
  account: string,
): Places {
  return {
    get(app) {
      try {
        const value: unknown = JSON.parse(
          storage.getItem(key(account, app)) ?? "null",
        );
        if (typeof value !== "object" || value === null) return undefined;
        const { x, y, width, height } = value as Partial<Rect>;
        return [x, y, width, height].every((n) => Number.isFinite(n))
          ? (value as Rect)
          : undefined;
      } catch {
        return undefined;
      }
    },
    set(app, rect) {
      try {
        storage.setItem(key(account, app), JSON.stringify(rect));
      } catch {
        // Full or refused storage: the window opens at its usual place next time.
      }
    },
  };
}
