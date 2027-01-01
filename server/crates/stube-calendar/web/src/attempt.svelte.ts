import { ProblemError } from "@stube/sdk";
import { tooOldToRepeat, unanswered } from "@stube/ui";
import { signedOut } from "./api.ts";
import { retryAfter } from "./client.ts";

/** A request that may have arrived. It is only sent again as it was. */
export interface Attempt<T> {
  started: number;
  send: () => Promise<T>;
}

/** The state of one keyed attempt, shared by the address and subscription forms. */
export class KeyedSave<T> {
  busy = $state(false);
  failed = $state<string>();
  unconfirmed = $state.raw<Attempt<T>>();

  get locked(): boolean {
    return this.busy || this.unconfirmed !== undefined;
  }
}

export interface Steps<T> {
  prepare: () => Attempt<T>;
  done: (value: T) => void | Promise<void>;
  aborted: () => boolean;
  before?: () => void;
  invalid: (pointer: string | undefined) => void;
  limited: (wait: number | undefined, problem: ProblemError) => void;
  full?: () => void;
  refused: (detail: string | undefined) => void;
  signedOut: () => void;
  denied: (problem: ProblemError) => void;
  lost: () => void;
  tooOld: () => void;
}

/** One attempt of a keyed change, repeating only the same request after an uncertain answer. */
export async function attempt<T>(
  save: KeyedSave<T>,
  steps: Steps<T>,
): Promise<void> {
  if (save.busy) return;
  save.failed = undefined;
  steps.before?.();
  if (save.unconfirmed && tooOldToRepeat(save.unconfirmed.started)) {
    save.unconfirmed = undefined;
    steps.tooOld();
    return;
  }
  const uncertain = save.unconfirmed !== undefined;
  const sent = (save.unconfirmed ??= steps.prepare());
  save.busy = true;
  try {
    const value = await sent.send();
    save.unconfirmed = undefined;
    await steps.done(value);
  } catch (error) {
    if (steps.aborted()) return;
    const problem = error instanceof ProblemError ? error : undefined;
    if (signedOut(error)) {
      steps.signedOut();
    } else if (problem && [401, 403, 404].includes(problem.status)) {
      save.unconfirmed = undefined;
      steps.denied(problem);
    } else if (problem?.status === 400) {
      save.unconfirmed = undefined;
      const pointer = problem.errors[0]?.pointer;
      steps.invalid(pointer);
    } else if (problem?.status === 429) {
      // A rate limit on a first try changed nothing. After an uncertain try, keep the
      // request so that the next try is the same one.
      if (!uncertain) save.unconfirmed = undefined;
      const wait = retryAfter(problem);
      steps.limited(wait, problem);
    } else if (problem?.status === 507 && steps.full) {
      save.unconfirmed = undefined;
      steps.full();
    } else if (problem && !unanswered(problem)) {
      save.unconfirmed = undefined;
      const detail =
        problem.errors[0]?.detail ?? problem.detail ?? problem.title;
      steps.refused(detail);
    } else {
      steps.lost();
    }
  } finally {
    save.busy = false;
  }
}
