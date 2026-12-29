import { SvelteMap } from "svelte/reactivity";
import type { ModuleContext } from "@stube/sdk";
import { request, type Calendar } from "./api.ts";

interface Choice {
  hidden: boolean;
  /**
   * `here`: only on this page, until it is opened again. `saving`: on its way to the server.
   * `saved`: the server has it, and the next list says so too.
   */
  state: "here" | "saving" | "saved";
  /** What to go back to when it cannot be saved. */
  before?: Choice | undefined;
}

/** Which calendars this person hides. The server keeps it, so it is the same on each device. */
export class Hiding {
  readonly #ctx: ModuleContext;
  /** What this page knows better than the last list, by calendar. */
  readonly #choices = new SvelteMap<string, Choice>();
  /** One save at a time, so that the last choice is the one that stays. */
  #queue: Promise<unknown> = Promise.resolve();

  constructor(ctx: ModuleContext) {
    this.#ctx = ctx;
  }

  hides({ id, hidden = false }: Calendar) {
    return this.#choices.get(id)?.hidden ?? hidden;
  }

  /** The server may still leave out a calendar that is shown here. */
  get needsAll() {
    return [...this.#choices.values()].some(({ hidden }) => !hidden);
  }

  /** Shows a calendar on this page and leaves the person's choice as it is. */
  showHere(id: string) {
    this.#choices.set(id, { hidden: false, state: "here" });
  }

  /** Keeps the choice. When that fails, it is undone and the error is the answer. */
  async keep(place: Calendar, hidden: boolean): Promise<unknown> {
    const { id } = place;
    // A server from before this was kept.
    if (place.hidden === undefined) {
      this.#choices.set(id, { hidden, state: "here" });
      return undefined;
    }
    const current = this.#choices.get(id);
    const before = current?.state === "saving" ? current.before : current;
    const choice: Choice = { hidden, state: "saving", before };
    this.#choices.set(id, choice);
    const save = async () => {
      if (this.#choices.get(id) !== choice) return undefined;
      const path = `/api/calendar/v1/calendars/${id.split(":").at(-1) ?? ""}/display`;
      try {
        await request(this.#ctx, path, {
          method: "PATCH",
          headers: {
            "Content-Type": "application/json",
            "Idempotency-Key": JSON.stringify(crypto.randomUUID()),
          },
          body: JSON.stringify({ hidden }),
        });
      } catch (error) {
        // A newer choice, or an empty page, has no use for this answer.
        if (this.#choices.get(id) !== choice) return undefined;
        if (choice.before) this.#choices.set(id, choice.before);
        else this.#choices.delete(id);
        return error;
      }
      const saved: Choice = { hidden, state: "saved" };
      const now = this.#choices.get(id);
      if (now === choice) this.#choices.set(id, saved);
      else if (now?.state === "saving") now.before = saved;
      return undefined;
    };
    const done = this.#queue.then(save);
    this.#queue = done;
    return done;
  }

  /** What a person just put somewhere is never hidden from them, also when that is not saved. */
  async reveal(place: Calendar | undefined) {
    if (!place || !(place.hidden || this.hides(place))) return;
    if (await this.keep(place, false)) this.showHere(place.id);
  }

  /** What a list that is asked for now will say too. */
  known() {
    return [...this.#choices].filter(([, { state }]) => state === "saved");
  }

  /** Takes over a new list, which was asked for when `known` was. */
  settle(places: Calendar[], known: [string, Choice][]) {
    for (const [id, choice] of known)
      if (this.#choices.get(id) === choice) this.#choices.delete(id);
    for (const { id, hidden } of places) {
      const choice = this.#choices.get(id);
      if (choice?.state === "here" && choice.hidden === hidden) this.#choices.delete(id);
    }
  }

  clear() {
    this.#choices.clear();
  }
}
