import { ProblemError } from "@stube/sdk";
import type { Calendar } from "./api.ts";

/** How often the list is asked again while a read is followed. */
export const FOLLOW_EVERY = 2_000;
/** How long a requested read is followed. */
export const FOLLOW_LIMIT = 30_000;

/** What the list said about a subscription before a read was requested. */
export interface Snapshot {
  state: string;
  refreshed_at: string | null;
  problem: string | null;
  skipped: number | null;
  private: number | null;
}

export const snapshotOf = (
  subscription: Calendar["subscription"] | null | undefined,
): Snapshot | undefined =>
  subscription
    ? {
        state: subscription.state,
        refreshed_at: subscription.refreshed_at,
        problem: subscription.problem ?? null,
        skipped: subscription.skipped ?? null,
        private: subscription.private ?? null,
      }
    : undefined;

const same = (before: Snapshot, after: NonNullable<Calendar["subscription"]>) =>
  before.state === after.state &&
  before.refreshed_at === after.refreshed_at &&
  before.problem === (after.problem ?? null) &&
  before.skipped === (after.skipped ?? null) &&
  before.private === (after.private ?? null);

/** What a requested read did, as far as the list shows it. */
export type Followed =
  | "updated"
  | "failed"
  | "waiting"
  | "checked"
  | "gone"
  | "unreachable";

export interface FollowOptions {
  id: string;
  before: Snapshot;
  read: () => Promise<Calendar[]>;
  update: (items: Calendar[]) => void;
  done: (now: Calendar | undefined, result: Followed) => void | Promise<void>;
  fail: (error: unknown) => void;
  every?: number;
  limit?: number;
}

/** Asks the list again for a read that was requested, and stops at `limit` or on `stop`. */
export function follow({
  id,
  before,
  read,
  update,
  done,
  fail,
  every = FOLLOW_EVERY,
  limit = FOLLOW_LIMIT,
}: FollowOptions): { stop: () => void } {
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let cutoff: ReturnType<typeof setTimeout> | undefined;
  let succeeded = false;
  let state = before.state;
  const active = () => !stopped;
  const until = Date.now() + limit;
  const clearCutoff = () => {
    if (cutoff !== undefined) clearTimeout(cutoff);
    cutoff = undefined;
  };
  const stop = () => {
    stopped = true;
    if (timer !== undefined) clearTimeout(timer);
    timer = undefined;
    clearCutoff();
  };
  /** The list does not show a second failure for the same reason. */
  const timeout = (): Followed => {
    if (!succeeded) return "unreachable";
    if (state === "waiting") return "waiting";
    return state === "failing" ? "failed" : "checked";
  };
  const finish = async (now: Calendar | undefined, result: Followed) => {
    if (!active()) return;
    stop();
    await done(now, result);
  };
  const schedule = () => {
    if (!active()) return;
    if (Date.now() >= until) {
      void finish(undefined, timeout());
      return;
    }
    const wait = Math.min(every, Math.max(0, until - Date.now()));
    timer = setTimeout(() => {
      timer = undefined;
      void step();
    }, wait);
  };
  const step = async () => {
    if (!active()) return;
    const left = until - Date.now();
    if (left <= 0) {
      await finish(undefined, timeout());
      return;
    }
    cutoff = setTimeout(() => {
      cutoff = undefined;
      void finish(undefined, timeout());
    }, left);
    let items: Calendar[];
    try {
      items = await read();
    } catch (error) {
      clearCutoff();
      if (!active()) return;
      const problem = error instanceof ProblemError ? error : undefined;
      if (problem && [401, 403, 404].includes(problem.status)) {
        stop();
        fail(error);
        return;
      }
      schedule();
      return;
    }
    clearCutoff();
    if (!active()) return;
    succeeded = true;
    update(items);
    const now = items.find((one) => one.id === id);
    const after = now?.subscription;
    if (!after) {
      await finish(now, "gone");
      return;
    }
    state = after.state;
    const changed = !same(before, after);
    const stored =
      after.refreshed_at != null && after.refreshed_at !== before.refreshed_at;
    if (changed) {
      const result: Followed =
        stored || (after.state === "current" && before.state !== "current")
          ? "updated"
          : after.state === "failing"
            ? "failed"
            : after.state === "waiting"
              ? "waiting"
              : "checked";
      await finish(now, result);
      return;
    }
    if (Date.now() >= until) {
      await finish(now, timeout());
      return;
    }
    schedule();
  };
  void step();
  return { stop };
}
