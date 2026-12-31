import type { NoteTexts } from "./texts/note.ts";

interface Unsaved {
  readonly name: string;
  /** Whether some text is in no file yet. */
  readonly unsaved: () => boolean;
  readonly save: () => Promise<unknown>;
  /** Why the last save failed; empty when it did not. */
  readonly why: () => string;
}

/** Saves what is unsaved before a page goes, and asks before text goes that could not be saved. */
export class Asking {
  /** What stays unsaved, while the person is asked about it in `LeaveQuestion.svelte`. */
  question = $state<string>();
  answer: (leave: boolean) => void = () => undefined;
  #leaving: Promise<boolean> | undefined;
  readonly #texts: NoteTexts;

  constructor(texts: NoteTexts) {
    this.#texts = texts;
  }

  leave(note: Unsaved): Promise<boolean> {
    return (this.#leaving ??= this.#ask(note).finally(() => {
      this.#leaving = undefined;
      this.question = undefined;
    }));
  }

  async #ask({ name, unsaved, save, why }: Unsaved): Promise<boolean> {
    const answered = new Promise<boolean>((resolve) => {
      this.answer = resolve;
    });
    const slow = setTimeout(() => {
      this.question = this.#texts.leave.saving(name);
    }, 1000);
    let over = false;
    const attempt = async (): Promise<void> => {
      await save();
      if (over) return;
      // Words typed while an older text was saved have no refusal to tell: they are saved next.
      if (unsaved() && !why()) return attempt();
      clearTimeout(slow);
      if (unsaved()) this.question = `${name}: ${why()}`;
      else this.answer(true);
    };
    void attempt();
    const yes = await answered;
    over = true;
    clearTimeout(slow);
    return yes;
  }
}
