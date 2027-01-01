import type { ModulePackage, ModulePackageAction } from "./api.ts";

/** How an action differs from the one in the version approved last. */
export type Change = "same" | "new" | "more";

const EFFECTS = ["read", "write", "delete"];

/** Whether `next` may do more than `before`: a stronger effect, or it stopped asking. */
const doesMore = (
  before: ModulePackageAction,
  next: ModulePackageAction,
): boolean =>
  EFFECTS.indexOf(next.effect) > EFFECTS.indexOf(before.effect) ||
  (before.asks && !next.asks);

/**
 * The version that an approval of `next` is compared with, and the one that is kept after it.
 * It is `next` itself if that was stopped and starts again.
 */
export const approvedLast = (
  next: ModulePackage,
  all: readonly ModulePackage[],
): ModulePackage | undefined =>
  all.find((v) => v.last_approved && v.module_id === next.module_id);

/** What changes for the household if `next` comes after `last`. */
export function compare(
  next: ModulePackage,
  last: ModulePackage | undefined,
): {
  actions: readonly { action: ModulePackageAction; change: Change }[];
  gone: readonly ModulePackageAction[];
} {
  const before = new Map(last?.actions.map((a) => [a.action, a]));
  const names = new Set(next.actions.map((a) => a.action));
  return {
    actions: next.actions.map((action) => {
      const old = before.get(action.action);
      if (!last) return { action, change: "same" };
      if (!old) return { action, change: "new" };
      return { action, change: doesMore(old, action) ? "more" : "same" };
    }),
    gone: [...before.values()].filter((a) => !names.has(a.action)),
  };
}

/**
 * The version that runs now, if approving `next` deletes it: besides `next`, only the version
 * approved last stays.
 */
export const lost = (
  next: ModulePackage,
  all: readonly ModulePackage[],
): ModulePackage | undefined =>
  next.last_approved
    ? undefined
    : all.find(
        (v) =>
          v.running &&
          !v.last_approved &&
          v.module_id === next.module_id &&
          v.id !== next.id,
      );
