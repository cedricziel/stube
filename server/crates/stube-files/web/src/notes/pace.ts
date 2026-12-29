/** When a note is saved while somebody writes in it (notes-daily-use design D7). */

/** Without typing for this long, what is there is saved. */
export const PAUSE_MS = 5000;
/** Somebody who never pauses is saved this often. */
export const LONGEST_MS = 30_000;
/** The first new try after a save that got no answer or no space. Each further one waits twice as long. */
const RETRY_MS = 5000;

export class Pace {
  readonly #save: () => void;
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** When the oldest text that is not saved was typed. */
  #since: number | undefined;
  #tries = 0;

  constructor(save: () => void) {
    this.#save = save;
  }

  typed(): void {
    const now = Date.now();
    this.#since ??= now;
    this.#in(Math.max(0, Math.min(PAUSE_MS, this.#since + LONGEST_MS - now)));
  }

  /** No answer came, or there was no space: tries again by itself. */
  again(): void {
    this.#in(Math.min(RETRY_MS * 2 ** this.#tries, LONGEST_MS));
    this.#tries += 1;
  }

  /** A save begins. It may get no answer again, so the tries still count. */
  saving(): void {
    clearTimeout(this.#timer);
    this.#since = undefined;
  }

  /** The server answered. */
  answered(): void {
    this.#tries = 0;
  }

  /** Nothing is left to save. */
  stop(): void {
    this.saving();
    this.answered();
  }

  #in(ms: number): void {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => {
      this.#since = undefined;
      this.#save();
    }, ms);
  }
}
