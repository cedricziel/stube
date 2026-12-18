/**
 * The shell's task list behind `ctx.progress` (design D3). Entries are kept per module and task id
 * for the life of the page: they outlive the window that reported them and end on `null`.
 */
import type { ProgressState, Unsubscribe } from "@stube/sdk";

export interface ProgressTask {
  readonly module: string;
  readonly id: string;
  readonly label: string;
  /** Always within `0` and `total` when there is one. */
  readonly done: number;
  /** Null while the total is unknown. */
  readonly total: number | null;
}

export class Progress {
  readonly #tasks = new Map<string, ProgressTask>();
  #list: readonly ProgressTask[] | null = null;
  readonly #listeners = new Set<() => void>();

  /** Running tasks, in the order they first reported. */
  get tasks(): readonly ProgressTask[] {
    this.#list ??= [...this.#tasks.values()];
    return this.#list;
  }

  report(module: string, id: string, state: ProgressState | null): void {
    const key = JSON.stringify([module, id]);
    if (state === null) {
      if (!this.#tasks.delete(key)) return;
    } else {
      const total =
        state.total !== null && Number.isFinite(state.total) && state.total >= 0
          ? state.total
          : null;
      const done = Number.isFinite(state.done) ? Math.max(state.done, 0) : 0;
      this.#tasks.set(key, {
        module,
        id,
        label: state.label,
        done: total === null ? done : Math.min(done, total),
        total,
      });
    }
    this.#list = null;
    for (const cb of this.#listeners) cb();
  }

  subscribe(cb: () => void): Unsubscribe {
    this.#listeners.add(cb);
    return () => this.#listeners.delete(cb);
  }
}
