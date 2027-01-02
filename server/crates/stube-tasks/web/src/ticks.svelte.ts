import type { components } from "@stube/sdk/openapi";

export type Row =
  components["schemas"]["ShoppingItem"] | components["schemas"]["WeeklyChore"];
/** What was asked of a task by its box. */
interface Tick {
  row: Row;
  /** The list it is in. */
  list: string;
  /** What the box shows for it. */
  to: boolean;
  /** `lost`: nobody knows whether it was made, so nothing after it is sent. */
  state: "waiting" | "sent" | "made" | "lost";
  /** Sends it with a key of its own, the same each time. */
  send: () => Promise<Row>;
  /** It was sent before. */
  again?: boolean;
}
/** A change that the server did not make, and why. */
export interface Refused {
  id: string;
  name: string;
  why: string;
}
/** What the window does for its boxes. */
interface Host {
  prepare: (row: Row) => () => Promise<Row>;
  name: (row: Row) => string;
  isDone: (row: Row) => boolean;
  /** Why the server refused it. Nothing when the answer does not say what happened. */
  refusal: (error: unknown) => string | undefined;
  /** Reads the list, and says whether the task is still as it was. */
  unchanged: (row: Row, list: string) => Promise<boolean>;
  read: () => Promise<void>;
  /** Without the window, these say it on the page. */
  sayRefused: (name: string, why: string) => void;
  sayLost: (name: string, waiting: number, retry: () => void) => void;
  /** Why what still waits is not sent when access ends. */
  denied: string;
}
/** The list is read this long after the last answer, so no row moves under the next tick. */
const REST = 700;
/** Ticks whose window closed before they were sent, by what the page's windows share. */
const left = new WeakMap<object, Ticks>();

/** The boxes of a window, with what an earlier one still has to send. */
export function ticksOf(page: object, host: Host): Ticks {
  const earlier = left.get(page);
  left.delete(page);
  if (!earlier) return new Ticks(page, host);
  earlier.join(host);
  return earlier;
}

/**
 * The boxes of a window. Each is taken at once and sent after the one before it, whichever list
 * is open and also after the window closed. The list is read once, after the last answer.
 */
class Ticks {
  #all = $state.raw<readonly Tick[]>([]);
  #rest = $state.raw<ReturnType<typeof setTimeout>>();
  #sending = false;
  #away = false;
  readonly #page: object;
  #host: Host;
  refused = $state.raw<readonly Refused[]>([]);

  constructor(page: object, host: Host) {
    this.#page = page;
    this.#host = host;
  }

  // No `$derived`: it would end with the window that made it.
  get lost() {
    return this.#all.find(({ state }) => state === "lost");
  }

  get waiting() {
    return this.#all.filter(({ state }) => state === "waiting").length;
  }

  /** More is to come: an answer, or the read after the last one. */
  get moving() {
    return !this.lost && (this.#rest !== undefined || this.#unsent.length > 0);
  }

  get #unsent() {
    return this.#all.filter(({ state }) => state !== "made");
  }

  /** What the box of a task shows, if something was asked of it. */
  shows(id: string): boolean | undefined {
    const tick = this.#of(id);
    return tick && (tick.state === "lost" ? !tick.to : tick.to);
  }

  /** The box cannot change now: its answer is awaited, or what was done cannot be undone here. */
  holds(id: string): boolean {
    const tick = this.#of(id);
    if (this.lost) return true;
    return (
      tick?.state === "sent" ||
      (tick?.state === "made" && !this.#host.isDone(tick.row) === tick.to)
    );
  }

  press(row: Row, list: string) {
    if (this.holds(row.id)) return;
    const before = this.#of(row.id);
    const others = this.#all.filter((tick) => tick !== before);
    this.refused = this.refused.filter(({ id }) => id !== row.id);
    if (before?.state === "waiting") this.#set(others);
    else {
      const now = before?.row ?? row;
      this.#set([
        ...others,
        {
          row: now,
          list,
          to: !this.#host.isDone(now),
          state: "waiting",
          send: this.#host.prepare(now),
        },
      ]);
    }
    void this.#run();
  }

  retry() {
    const { lost } = this;
    if (!lost) return;
    this.#put(lost, { ...lost, state: "waiting", again: true });
    void this.#run();
  }

  /** What a list that is read from now on says itself. */
  made(): readonly unknown[] {
    return this.#all.filter(({ state }) => state === "made");
  }

  /** The list was read. */
  read(made: readonly unknown[], has: (id: string) => boolean, gone: string) {
    this.#set(this.#all.filter((tick) => !made.includes(tick)));
    this.refused = this.refused.filter(
      ({ id, why }) => why !== gone || !has(id),
    );
  }

  /** Another list opens. What was refused was seen, unless it still waits for the last answer. */
  turn() {
    if (!this.moving) this.refused = [];
  }

  /** The window closes. The page goes on with what was not sent. */
  leave() {
    if (this.#away) return;
    this.#away = true;
    const unseen = this.moving ? this.refused : [];
    const { lost } = this;
    this.#clear();
    for (const { name, why } of unseen) this.#host.sayRefused(name, why);
    if (!this.#all.length) return;
    left.set(this.#page, this);
    if (lost) this.#sayLost(lost);
  }

  join(host: Host) {
    this.#host = host;
    this.#away = false;
  }

  /** The person has no access any more. */
  drop() {
    const names = this.#unsent.map(({ row }) => this.#host.name(row));
    this.#set([]);
    this.#clear();
    if (this.#away && names.length)
      this.#host.sayRefused(names.join(", "), this.#host.denied);
  }

  /** Leaves only what was not sent. */
  #clear() {
    clearTimeout(this.#rest);
    this.#rest = undefined;
    this.#set(this.#unsent);
    this.refused = [];
  }

  #of(id: string) {
    return this.#all.find(({ row }) => row.id === id);
  }

  #put(tick: Tick, now?: Tick) {
    this.#set(this.#all.flatMap((one) => (one === tick ? (now ?? []) : one)));
  }

  #set(all: readonly Tick[]) {
    this.#all = all;
    if (this.#unsent.length) addEventListener("beforeunload", this.#ask);
    else removeEventListener("beforeunload", this.#ask);
  }

  /** Nobody is there to ask once the shell hid the page, because its session ended. */
  readonly #ask = (event: Event) => {
    if (!document.documentElement.hidden) event.preventDefault();
  };

  #sayLost({ row }: Tick) {
    this.#host.sayLost(this.#host.name(row), this.waiting, () => {
      this.retry();
    });
  }

  async #run() {
    clearTimeout(this.#rest);
    this.#rest = undefined;
    if (this.#sending) return;
    this.#sending = true;
    try {
      let next: Tick | undefined;
      while (
        !this.lost &&
        !document.documentElement.hidden &&
        (next = this.#all.find(({ state }) => state === "waiting"))
      )
        await this.#send(next);
    } finally {
      this.#sending = false;
    }
    if (this.#away) {
      if (this.lost) return;
      this.#set([]);
      left.delete(this.#page);
      return;
    }
    if (this.lost || (!this.#all.length && !this.refused.length)) return;
    this.#rest = setTimeout(() => {
      this.#rest = undefined;
      void this.#host.read();
    }, REST);
  }

  async #send(tick: Tick) {
    const sent: Tick = { ...tick, state: "sent" };
    this.#put(tick, sent);
    try {
      const row = await sent.send();
      this.#put(sent, { ...sent, row, state: "made" });
    } catch (error) {
      // Dropped meanwhile.
      if (!this.#all.includes(sent)) return;
      const { id } = sent.row;
      const why = this.#host.refusal(error);
      // Sent twice, a refusal can also mean that the first one is still being made.
      if (
        why === undefined ||
        (sent.again && (await this.#host.unchanged(sent.row, sent.list)))
      ) {
        const lost: Tick = { ...sent, state: "lost" };
        this.#put(sent, lost);
        if (this.#away) this.#sayLost(lost);
        return;
      }
      this.#put(sent);
      const name = this.#host.name(sent.row);
      if (this.#away) this.#host.sayRefused(name, why);
      else this.refused = [...this.refused, { id, name, why }];
    }
  }
}
