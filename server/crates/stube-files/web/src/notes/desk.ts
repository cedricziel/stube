/**
 * Texts a person typed and that are not in their file yet. A note is saved when they leave it, and
 * its pane is gone by then, so the window keeps the text until the server confirmed it.
 */
import type { ApiAccess } from "@stube/sdk";
import type { Base, Report } from "../note-save.ts";
import { save } from "../note-save.ts";

export interface Draft {
  readonly base: Base;
  readonly parent: string;
  readonly name: string;
  readonly text: string;
}

export class Desk {
  readonly #api: ApiAccess;
  readonly #drafts = new Map<string, Draft>();
  readonly #running = new Map<string, Promise<Report>>();

  constructor(api: ApiAccess) {
    this.#api = api;
  }

  /** Whether some text is not confirmed yet. */
  get waiting(): boolean {
    return this.#drafts.size > 0;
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
    const run = (async () => {
      const earlier = await before;
      const base = earlier?.written?.base;
      return save(
        this.#api,
        base?.file === draft.base.file ? { ...draft, base } : draft,
      );
    })();
    this.#running.set(id, run);
    const report = await run;
    if (this.#running.get(id) === run) this.#running.delete(id);
    if (report.written && this.#drafts.get(id)?.text === draft.text)
      this.drop(id);
    return report;
  }

  /** What was typed into note `id` and could not be saved, once no save is running. */
  async left(id: string): Promise<Draft | undefined> {
    await this.#running.get(id);
    return this.#drafts.get(id);
  }

  /** Tries every text again. False when one is still not saved. */
  async saveAll(): Promise<boolean> {
    await Promise.all(this.#running.values());
    for (const [id, draft] of [...this.#drafts]) await this.save(id, draft);
    return !this.waiting;
  }
}
