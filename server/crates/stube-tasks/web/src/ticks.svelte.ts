/** What was asked of a task by its box. */
interface Tick<Row> {
  row: Row;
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
/** What the list does for its boxes. */
interface Host<Row> {
  prepare: (row: Row) => () => Promise<Row>;
  name: (row: Row) => string;
  isDone: (row: Row) => boolean;
  /** Why the server refused it. Nothing when the answer does not say what happened. */
  refusal: (error: unknown) => string | undefined;
  /** Reads the list, and says whether the task is still as it was. */
  unchanged: (row: Row) => Promise<boolean>;
  read: () => Promise<void>;
}
/** The list is read this long after the last answer, so no row moves under the next tick. */
const REST = 700;

/**
 * The boxes of a list. Each is taken at once and sent after the one before it. The list is read
 * once, after the last answer.
 */
export class Ticks<Row extends { id: string }> {
  #all = $state.raw<readonly Tick<Row>[]>([]);
  #rest = $state.raw<ReturnType<typeof setTimeout>>();
  #sending = false;
  readonly #host: Host<Row>;
  refused = $state.raw<readonly Refused[]>([]);
  readonly lost = $derived(this.#all.find(({ state }) => state === "lost"));
  readonly waiting = $derived(
    this.#all.filter(({ state }) => state === "waiting").length,
  );
  /** More is to come: an answer, or the read after the last one. */
  readonly moving = $derived(
    !this.lost &&
      (this.#rest !== undefined ||
        this.#all.some(({ state }) => state === "waiting" || state === "sent")),
  );

  constructor(host: Host<Row>) {
    this.#host = host;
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

  press(row: Row) {
    if (this.holds(row.id)) return;
    const before = this.#of(row.id);
    const others = this.#all.filter((tick) => tick !== before);
    this.refused = this.refused.filter(({ id }) => id !== row.id);
    if (before?.state === "waiting") this.#all = others;
    else {
      const now = before?.row ?? row;
      this.#all = [
        ...others,
        {
          row: now,
          to: !this.#host.isDone(now),
          state: "waiting",
          send: this.#host.prepare(now),
        },
      ];
    }
    void this.#run();
  }

  retry() {
    const { lost } = this;
    if (!lost) return;
    this.#put(lost, { ...lost, state: "waiting", again: true });
    void this.#run();
  }

  /** The list was read and says itself what was made. */
  read(has: (id: string) => boolean, gone: string) {
    this.#all = this.#all.filter(({ state }) => state !== "made");
    this.refused = this.refused.filter(
      ({ id, why }) => why !== gone || !has(id),
    );
  }

  clear() {
    clearTimeout(this.#rest);
    this.#rest = undefined;
    this.#all = [];
    this.refused = [];
  }

  #of(id: string) {
    return this.#all.find(({ row }) => row.id === id);
  }

  #put(tick: Tick<Row>, now?: Tick<Row>) {
    this.#all = this.#all.flatMap((one) => (one === tick ? (now ?? []) : one));
  }

  async #run() {
    clearTimeout(this.#rest);
    this.#rest = undefined;
    if (this.#sending) return;
    this.#sending = true;
    try {
      let next: Tick<Row> | undefined;
      while (
        !this.lost &&
        (next = this.#all.find(({ state }) => state === "waiting"))
      )
        await this.#send(next);
    } finally {
      this.#sending = false;
    }
    if (this.lost || (!this.#all.length && !this.refused.length)) return;
    this.#rest = setTimeout(() => {
      this.#rest = undefined;
      void this.#host.read();
    }, REST);
  }

  async #send(tick: Tick<Row>) {
    const sent: Tick<Row> = { ...tick, state: "sent" };
    this.#put(tick, sent);
    try {
      const row = await sent.send();
      this.#put(sent, { ...sent, row, state: "made" });
    } catch (error) {
      // Cleared meanwhile: this person has no access any more, or left.
      if (!this.#all.includes(sent)) return;
      const why = this.#host.refusal(error);
      // Sent twice, a refusal can also mean that the first one is still being made.
      if (
        why === undefined ||
        (sent.again && (await this.#host.unchanged(sent.row)))
      ) {
        this.#put(sent, { ...sent, state: "lost" });
        return;
      }
      this.#put(sent);
      const { id } = sent.row;
      this.refused = [
        ...this.refused,
        { id, name: this.#host.name(sent.row), why },
      ];
    }
  }
}
