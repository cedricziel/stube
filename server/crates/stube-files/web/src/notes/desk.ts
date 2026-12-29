/**
 * Texts a person typed and that are not in their file yet. A note is saved when they leave it, and
 * its pane is gone by then, so the window keeps the text until the server confirmed it.
 */
import type { ApiAccess } from "@stube/sdk";
import { SvelteMap } from "svelte/reactivity";
import type { Base, Report } from "../note-save.ts";
import { save, saveCopy } from "../note-save.ts";
import type { Ticks } from "../note-tick.ts";
import { Adding } from "./adding.svelte.ts";

export interface Draft {
  /** The version it replaces; unset for a note that has no file yet. */
  readonly base: Base | undefined;
  /** The notebook it was started in. It is saved there or nowhere, unless the person says so. */
  readonly book: string;
  /** Null when the person cannot see the folder of the note. */
  readonly parent: string | null;
  /** The path of a folder in `parent` a new note goes into, made with it where it is missing. */
  readonly within?: string | undefined;
  readonly name: string;
  readonly text: string;
}

/** Two texts as one, when the code for it is there. Otherwise both are kept. */
export const join = (base: string, mine: string, theirs: string): Promise<string | undefined> =>
  import("./join.ts").then(
    ({ joined }) => joined(base, mine, theirs),
    () => undefined,
  );

interface Running {
  /** What the save replaces. */
  readonly from: Base | undefined;
  readonly text: string;
  readonly report: Promise<Report>;
}

const same = (a: Base | undefined, b: Base | undefined): boolean =>
  a !== undefined && a.file === b?.file && a.etag === b.etag;

export class Desk {
  readonly #api: ApiAccess;
  readonly #drafts = new SvelteMap<string, Draft>();
  readonly #running = new SvelteMap<string, Running>();
  /** The ticks of the notes opened here, which may still be on their way. */
  readonly #ticks = new SvelteMap<string, Ticks>();

  /** The pictures on their way into the notes opened here. */
  readonly #adding = new SvelteMap<string, Adding>();

  constructor(api: ApiAccess) {
    this.#api = api;
  }

  /** The pictures on their way into note `id`; `say` tells what happens when nobody has it open. */
  addingTo(id: string, say: (words: string) => void): Adding {
    const known = this.#adding.get(id);
    if (known) return known;
    const adding = new Adding(this.#api, this, id, say);
    this.#adding.set(id, adding);
    return adding;
  }

  /** Whether some picture is not in its note yet. */
  get adding(): boolean {
    return [...this.#adding.values()].some(({ items }) => items.length > 0);
  }

  /** Whether some text is not confirmed yet. */
  get waiting(): boolean {
    return this.#drafts.size > 0 || [...this.#ticks.values()].some((one) => one.waiting);
  }

  /** Lets the window wait for the ticks of a note. */
  follow(id: string, ticks: Ticks): void {
    this.#ticks.set(id, ticks);
  }

  /** Remembers a text without sending it. */
  hold(id: string, draft: Draft): void {
    this.#drafts.set(id, draft);
  }

  drop(id: string): void {
    this.#drafts.delete(id);
  }

  /** Saves `draft`, after an earlier save of the same note. */
  async save(id: string, draft: Draft): Promise<Report> {
    this.hold(id, draft);
    const before = this.#running.get(id);
    const report = (async () => {
      const last = (await before?.report)?.written?.base;
      // What was typed during a save goes on where that save went, also into a separate note.
      const goesOn =
        last &&
        (!draft.base ||
          draft.base.file === last.file ||
          same(draft.base, before?.from));
      const base = goesOn
        ? before?.from && last.text !== before.text
          ? // Somebody else's changes are there now, and this text does not have them yet.
            { ...before.from, text: before.text }
          : last
        : draft.base;
      return base
        ? save(this.#api, { ...draft, base, join })
        : saveCopy(this.#api, draft);
    })();
    const run: Running = { from: draft.base, text: draft.text, report };
    this.#running.set(id, run);
    const { written } = await report;
    if (this.#running.get(id) === run) this.#running.delete(id);
    if (written && this.#drafts.get(id)?.text === draft.text) this.drop(id);
    return report;
  }

  /** What was typed into note `id` and could not be saved, once no save is running. */
  async left(id: string): Promise<Draft | undefined> {
    await this.#ticks.get(id)?.flush();
    await this.#running.get(id)?.report;
    return this.#drafts.get(id);
  }

  /** A new note of `book` that could not be saved, by its ID here. */
  unsaved(book: string): string | undefined {
    return this.#idle.find(([, one]) => !one.base && one.book === book)?.[0];
  }

  /** A text that could not be saved and whose notebook is not among `books` any more. */
  astray(
    books: readonly { readonly id: string }[],
  ): [string, Draft] | undefined {
    return this.#idle.find(
      ([, one]) => !books.some(({ id }) => id === one.book),
    );
  }

  get #idle(): [string, Draft][] {
    return [...this.#drafts].filter(([id]) => !this.#running.has(id));
  }

  /** Tries every text again. False when one is still not saved. */
  async saveAll(): Promise<boolean> {
    await Promise.all([...this.#ticks.values()].map((one) => one.flush()));
    await Promise.all([...this.#running.values()].map((run) => run.report));
    for (const [id, draft] of [...this.#drafts]) await this.save(id, draft);
    return !this.waiting;
  }
}
