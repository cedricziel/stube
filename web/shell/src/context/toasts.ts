/** The shell's toast queue; `ctx.toast` and the shell's own notices add to it. */
import type { ToastOptions, Unsubscribe } from "@stube/sdk";

export interface Toast {
  readonly id: number;
  readonly message: string;
  readonly kind: NonNullable<ToastOptions["kind"]>;
  readonly action?: ToastOptions["action"];
}

export class Toasts {
  #list: readonly Toast[] = [];
  #next = 1;
  readonly #listeners = new Set<() => void>();

  get list(): readonly Toast[] {
    return this.#list;
  }

  show(message: string, opts: ToastOptions = {}): number {
    const id = this.#next++;
    const toast: Toast = {
      id,
      message,
      kind: opts.kind ?? "info",
      ...(opts.action && { action: opts.action }),
    };
    this.#set([...this.#list, toast]);
    return id;
  }

  dismiss(id: number): void {
    this.#set(this.#list.filter((t) => t.id !== id));
  }

  subscribe(cb: () => void): Unsubscribe {
    this.#listeners.add(cb);
    return () => this.#listeners.delete(cb);
  }

  #set(list: readonly Toast[]): void {
    this.#list = list;
    for (const cb of this.#listeners) cb();
  }
}
