/**
 * Texts a person typed and that are not in their file yet. A note is saved when they leave it, and
 * its pane is gone by then, so the window keeps the text until the server confirmed it.
 */
import type { ApiAccess } from "@stube/sdk";
import { SvelteMap } from "svelte/reactivity";
import type { Base, Report } from "../note-save.ts";
import {
  holding,
  keysOf,
  newKeysOf,
  save,
  saveCopy,
  tooOld,
} from "../note-save.ts";
import type { Ticks } from "../note-tick.ts";
import type { NoteTexts } from "../texts/note.ts";
import { Adding } from "./adding.svelte.ts";
import type { Held, Sent, Shelf } from "./shelf.ts";
import { titleOf } from "./tree.ts";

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
export const join = (
  base: string,
  mine: string,
  theirs: string,
): Promise<string | undefined> =>
  import("./join.ts").then(
    ({ joined }) => joined(base, mine, theirs),
    () => undefined,
  );

/** A text on the device that Notes does not save by itself. */
export interface Aside {
  readonly id: string;
  readonly draft: Draft;
  /** The new note may be there already. Otherwise its note cannot be opened any more. */
  readonly maybe?: true | undefined;
  /** The folder a new note for it was sent to without an answer. */
  readonly into?: string | null | undefined;
}

interface Running {
  /** What the save replaces. */
  readonly from: Base | undefined;
  readonly text: string;
  readonly report: Promise<Report>;
}

interface CopyRef {
  readonly id: string;
  readonly parent: string | null;
}

interface State {
  /** The pane's base when this state was made, to see whether the pane moved on. */
  readonly pane: Base | undefined;
  /** The version the next save replaces, once known. */
  readonly base: Base | undefined;
  readonly parent: string | null;
  readonly name: string;
  readonly within?: string | undefined;
  /** A separate note this text continues in after a conflict. */
  readonly copy?: CopyRef | undefined;
  /** The exact draft whose keyed write may have landed; replay before newer text. */
  readonly lost?:
    { readonly draft: Draft; readonly reconcile?: true } | undefined;
  /** `text` is saved in `file`, but its version could not be read yet. */
  readonly confirmed?:
    { readonly file: string; readonly text: string } | undefined;
}

type Written = NonNullable<Report["written"]>;
type Target = Pick<State, "pane" | "parent" | "name" | "within" | "copy">;

const same = (a: Base | undefined, b: Base | undefined): boolean =>
  a === undefined || b === undefined
    ? a === b
    : a.file === b.file && a.etag === b.etag;

const slot = (
  pane: Base | undefined,
  base: Base | undefined,
  parent: string | null,
  name: string,
  copy?: CopyRef,
  within?: string,
  more?: Pick<State, "lost" | "confirmed">,
): State => ({
  pane:
    pane === undefined
      ? undefined
      : {
          file: pane.file,
          etag: pane.etag,
          ...(pane.text !== undefined && { text: pane.text }),
        },
  base,
  parent,
  name,
  ...(copy ? { copy } : { within }),
  ...more,
});

export class Desk {
  readonly #api: ApiAccess;
  readonly #texts: NoteTexts;
  readonly #drafts = new SvelteMap<string, Draft>();
  readonly #running = new SvelteMap<string, Running>();
  readonly #states = new Map<string, State>();
  readonly #epoch = new Map<string, number>();
  /** Undo texts on the device whose refusal keeps them, by note. */
  readonly #undo = new Map<string, string>();
  #closing = false;
  /** The ticks of the notes opened here, which may still be on their way. */
  readonly #ticks = new SvelteMap<string, Ticks>();

  /** The pictures on their way into the notes opened here. */
  readonly #adding = new SvelteMap<string, Adding>();

  /** The newest text of each note, for the device. Typing gets here before a save does. */
  readonly #words = new Map<string, Draft>();
  /** Final saves of panes that went, including what they tell the person when done. */
  readonly #keeping = new Set<Promise<unknown>>();
  /** The saves on their way, as they are on the device. */
  readonly #sending = new Map<string, Sent>();
  readonly #shelf: Shelf | undefined;
  /** Texts from the device that nobody has open. */
  readonly #returned = new Set<string>();
  readonly #back: Promise<void>;
  #looked = false;
  /** Texts the person decides about, in the list. */
  readonly #gone = new SvelteMap<string, Aside>();
  /** The requests for a new note that such a text was sent with. */
  readonly #apart = new Map<string, Sent>();

  /** Without a `shelf` nothing outlives the page. */
  constructor(api: ApiAccess, texts: NoteTexts, shelf?: Shelf) {
    this.#api = api;
    this.#texts = texts;
    this.#shelf = shelf;
    shelf?.from((id) => this.#held(id));
    this.#back = this.#restore();
  }

  async #restore(later = false): Promise<void> {
    for (const { id, held, gone, maybe } of (await this.#shelf?.back(later)) ??
      []) {
      const { draft, sent, undo } = held;
      if (undo) this.#undo.set(id, draft.text);
      this.#words.set(id, draft);
      if (gone || maybe) {
        this.#aside({ id, draft, maybe }, sent);
        continue;
      }
      this.#drafts.set(id, draft);
      this.#returned.add(id);
      if (!sent) continue;
      if (!sent.draft.base) {
        const { parent, name, within } = sent.draft;
        this.#states.set(
          id,
          slot(undefined, undefined, parent, name, undefined, within, {
            lost: { draft: sent.draft },
          }),
        );
        continue;
      }
      const { file, text } = sent.draft.base;
      this.#states.set(
        id,
        slot(
          draft.base,
          sent.draft.base,
          draft.parent,
          draft.name,
          undefined,
          undefined,
          {
            lost: {
              draft: sent.draft,
              ...(sent.reconcile && { reconcile: true }),
            },
            ...(sent.reconcile &&
              text !== undefined && { confirmed: { file, text } }),
          },
        ),
      );
    }
  }

  /** What the device should have of note `id`. */
  #held(id: string): Held | undefined {
    const words = this.#words.get(id);
    if (!words) return undefined;
    const known = this.#states.get(id);
    const state = known && same(known.pane, words.base) ? known : undefined;
    const base = state?.confirmed
      ? { ...state.confirmed, etag: "" }
      : (state?.base ?? words.base);
    const lost = state?.lost;
    const sent =
      this.#sending.get(id) ??
      this.#apart.get(id) ??
      (lost && this.#sent(lost.draft, lost.reconcile));
    const undo =
      this.#undo.get(id) === words.text ||
      (state?.pane?.text !== undefined &&
        words.text === state.pane.text &&
        state.base?.text !== undefined &&
        state.base.text !== words.text);
    // An undo is news to the server only while a save before it may still land.
    if (!sent && words.text === base?.text && !undo) return undefined;
    // A new note goes by its newest first line until the server has it.
    const { parent, name } = (base && state) ?? words;
    return {
      draft: { ...words, base, parent, name },
      sent,
      ...(undo && { undo: true }),
    };
  }

  /** The exact request of a save, as the device keeps it. */
  #sent(draft: Draft, reconcile?: true): Sent {
    const { base, text } = draft;
    return {
      draft,
      keys: base ? keysOf({ base, text, reconcile }) : newKeysOf(draft),
      reconcile,
    };
  }

  /** Leaves a text to the person. */
  #aside(one: Aside, sent?: Sent): void {
    this.#drafts.delete(one.id);
    this.#returned.delete(one.id);
    const makes = sent && !sent.draft.base ? sent : undefined;
    if (makes) this.#apart.set(one.id, makes);
    this.#gone.set(one.id, { ...one, into: makes?.draft.parent });
  }

  /** A text the person decides about. It stays on the device until `drop`. */
  get gone(): Aside | undefined {
    return [...this.#gone.values()][0];
  }

  /** Makes a new note in `parent` from such a text. */
  async saveApart(id: string, parent: string): Promise<Report> {
    const one = this.#gone.get(id);
    if (!one) return this.#unsure();
    const draft: Draft = {
      ...one.draft,
      base: undefined,
      parent,
      within: undefined,
    };
    const before = this.#apart.get(id);
    this.#apart.set(id, { draft, keys: newKeysOf(draft, undefined, true) });
    await this.#shelf?.before(id);
    const report = await saveCopy(this.#api, draft, this.#texts);
    if (!report.written && !report.unsure) {
      // Nothing was made there, so what was known before still holds.
      if (before) this.#apart.set(id, before);
      else this.#apart.delete(id);
      await this.#shelf?.before(id);
    }
    return report;
  }

  /** Keeps what was typed on the device, before it is saved. */
  typed(id: string, draft: Draft): void {
    this.#words.set(id, draft);
    if (this.#undo.get(id) !== draft.text) this.#undo.delete(id);
    // Its page has something to save, and does that itself.
    if (draft.text !== draft.base?.text) this.#returned.delete(id);
    this.#shelf?.typed(id);
  }

  /** Saves the texts from the device that nobody has open. `told` hears what became of each. */
  async resume(told: (draft: Draft, report: Report) => void): Promise<void> {
    await this.#back;
    // A window that went may have let its texts go since.
    if (this.#looked) await this.#restore(true);
    this.#looked = true;
    for (const id of [...this.#returned]) {
      const draft = this.#drafts.get(id);
      if (!draft || !this.#returned.has(id) || this.#running.has(id)) continue;
      const report = await this.save(id, draft, true, true);
      if (report.unsure || report.later || report.aside) continue;
      this.#returned.delete(id);
      told(draft, report);
    }
  }

  /** Waits in `saveAll` for a final save, including what it says once done. */
  track(work: Promise<unknown>): void {
    this.#keeping.add(work);
    const done = (): void => {
      this.#keeping.delete(work);
    };
    void work.then(done, done);
  }

  /** Whether `text` is a refused undo kept in this window after a blocked close. */
  undoRetained(id: string, text: string): boolean {
    return !this.#returned.has(id) && this.#undo.get(id) === text;
  }

  /** Whether the window is closing. */
  get closing(): boolean {
    return this.#closing;
  }

  /** A window close is under way; an undo refused now waits for the next open. */
  beginClose(): void {
    this.#closing = true;
  }

  endClose(): void {
    this.#closing = false;
  }

  /** Lets the next window have what is on the device, once the saves on their way are over. */
  async close(): Promise<void> {
    this.#closing = true;
    // The panes go in the same step, and save what is in them.
    await Promise.resolve();
    await Promise.all([...this.#running.values()].map((run) => run.report));
    await this.#shelf?.close();
  }

  #unsure(): Report {
    const { unsure: message, unsureWhy: why } = this.#texts.save;
    return { message, why, unsure: true };
  }

  /** The pictures on their way into note `id`; `say` tells what happens when nobody has it open. */
  addingTo(id: string, say: (words: string) => void): Adding {
    const known = this.#adding.get(id);
    if (known) return known;
    const adding = new Adding(this.#api, this, id, say, this.#texts);
    this.#adding.set(id, adding);
    return adding;
  }

  /** Whether some picture is not in its note yet. */
  get adding(): boolean {
    return [...this.#adding.values()].some(({ items }) => items.length > 0);
  }

  /** Whether some text is not confirmed yet. One that was set aside waits on the device instead. */
  get waiting(): boolean {
    if ([...this.#gone.keys()].some((id) => !this.#shelf?.has(id))) return true;
    return (
      this.#drafts.size > 0 ||
      [...this.#ticks.values()].some((one) => one.waiting)
    );
  }

  /**
   * Whether the server has, or may have, text other than `text` for this note from a save that
   * is running, lost or accepted under another text.
   */
  unsettled(id: string, text: string, base?: Base): boolean {
    const running = this.#running.get(id);
    if (running) return running.text !== text;
    if (this.#undo.get(id) === text) return true;
    const state = this.#states.get(id);
    if (!state || (base !== undefined && !same(state.pane, base))) return false;
    if (state.lost) return true;
    return state.base?.text !== undefined && state.base.text !== text;
  }

  /** Lets the window wait for the ticks of a note; undefined forgets them. */
  follow(id: string, ticks: Ticks | undefined): void {
    if (ticks) this.#ticks.set(id, ticks);
    else this.#ticks.delete(id);
  }

  /** Remembers a text without sending it. */
  hold(id: string, draft: Draft): void {
    this.#drafts.set(id, draft);
    this.typed(id, draft);
  }

  /**
   * Forgets a text that was refused and then taken back to `shown`, the version the page knows. It
   * stays while the server has, or may have, another text than the page shows.
   */
  release(id: string, shown?: Base): void {
    const state = this.#states.get(id);
    if (this.#running.has(id) || state?.lost || state?.confirmed) {
      // A new note that was emptied again: what was sent stays, not the last letters of it.
      const sent = this.#drafts.get(id);
      if (!shown && sent && this.#words.get(id) !== sent) this.typed(id, sent);
      return;
    }
    // A save of before landed after all, and the page does not know that version.
    if (
      shown &&
      state?.base &&
      same(state.pane, shown) &&
      state.base.text !== shown.text
    )
      return;
    this.#drafts.delete(id);
    this.#undo.delete(id);
    if (this.#words.delete(id)) void this.#shelf?.write(id);
  }

  drop(id: string): void {
    this.#gone.delete(id);
    this.#apart.delete(id);
    this.#drafts.delete(id);
    this.#states.delete(id);
    this.#undo.delete(id);
    this.#epoch.set(id, (this.#epoch.get(id) ?? 0) + 1);
    this.#words.delete(id);
    this.#returned.delete(id);
    void this.#shelf?.write(id);
  }

  /** Whether `draft` takes back text that the server already accepted. */
  #isUndo(id: string, draft: Draft, state?: State): boolean {
    return (
      this.#undo.get(id) === draft.text ||
      (draft.base?.text !== undefined && draft.text === draft.base.text) ||
      (state?.pane?.text !== undefined && draft.text === state.pane.text)
    );
  }

  #current(id: string, epoch: number): boolean {
    return (this.#epoch.get(id) ?? 0) === epoch;
  }
  /** Retires only the lost attempt `lost` from `state` in this epoch, keeping its base and way. */
  #retireLost(
    id: string,
    epoch: number,
    state: State,
    lost: NonNullable<State["lost"]>,
  ): void {
    if (!this.#current(id, epoch)) return;
    const now = this.#states.get(id);
    if (now !== state || now.lost !== lost) return;
    this.#states.set(id, { ...now, lost: undefined });
  }

  /** Replaces the lost attempt with the accepted version and its destination, before a next save. */
  #settleLost(
    id: string,
    epoch: number,
    state: State,
    target: Target,
    base: Base | undefined,
    confirmed?: { readonly file: string; readonly text: string },
  ): void {
    if (!this.#current(id, epoch)) return;
    const now = this.#states.get(id);
    if (now !== state || now.lost === undefined) return;
    this.#states.set(
      id,
      slot(
        target.pane,
        confirmed ? undefined : base,
        target.parent,
        target.name,
        target.copy,
        target.within,
        confirmed ? { confirmed } : undefined,
      ),
    );
  }

  /** Sends one exact draft, which is on the device by then. */
  async #send(
    id: string,
    draft: Draft,
    copy?: CopyRef,
    reconcile = false,
    exact = false,
  ): Promise<Report> {
    try {
      if (this.#shelf) {
        this.#sending.set(id, this.#sent(draft, reconcile ? true : undefined));
        await this.#shelf.before(id);
      }
      const report = draft.base
        ? await save(
            this.#api,
            {
              ...draft,
              base: draft.base,
              ...(!exact && { join }),
              ...(reconcile && { reconcile: true }),
            },
            this.#texts,
          )
        : await saveCopy(this.#api, draft, this.#texts);
      if (!copy || !report.written || report.written.copy) return report;
      return {
        ...report,
        written: {
          ...report.written,
          copy: copy.id,
          ...(copy.parent !== null && { parent: copy.parent }),
        },
      };
    } finally {
      this.#sending.delete(id);
    }
  }

  /** Remembers a confirmed version, or the base to reconcile when the file also changed. */
  #learn(
    id: string,
    epoch: number,
    pane: Base | undefined,
    written: Written,
    text: string,
    parent: string | null,
    within?: string,
    copy?: CopyRef,
  ): boolean {
    if (!written.base) return false;
    if (!this.#current(id, epoch)) return true;
    const nextCopy = written.copy
      ? { id: written.copy, parent: written.parent ?? parent }
      : copy;
    if (written.base.text !== text) {
      this.#states.set(
        id,
        slot(
          pane,
          undefined,
          nextCopy ? (written.parent ?? parent) : parent,
          written.name,
          nextCopy,
          within,
          {
            confirmed: { file: written.base.file, text },
          },
        ),
      );
      return true;
    }
    if (pane !== undefined) {
      this.#states.delete(id);
      return true;
    }
    // A new note keeps only the file's version between direct saves, never its text.
    this.#states.set(
      id,
      slot(
        pane,
        { file: written.base.file, etag: written.base.etag },
        nextCopy ? (written.parent ?? parent) : parent,
        written.name,
        nextCopy,
        within,
      ),
    );
    return true;
  }

  #result(
    id: string,
    epoch: number,
    target: Target,
    base: Base | undefined,
    sent: Draft,
    result: Report,
    confirmed?: { readonly file: string; readonly text: string },
  ): Report {
    if (!this.#current(id, epoch)) return result;
    if (result.written) {
      if (
        this.#learn(
          id,
          epoch,
          target.pane,
          result.written,
          sent.text,
          target.parent,
          target.within,
          target.copy,
        )
      )
        return result;
      const nextCopy = result.written.copy
        ? {
            id: result.written.copy,
            parent: result.written.parent ?? target.parent,
          }
        : target.copy;
      const file = nextCopy?.id ?? base?.file ?? confirmed?.file;
      if (file)
        this.#states.set(
          id,
          slot(
            target.pane,
            undefined,
            nextCopy ? (result.written.parent ?? target.parent) : target.parent,
            result.written.name,
            nextCopy,
            target.within,
            { confirmed: { file, text: sent.text } },
          ),
        );
      return result;
    }
    this.#states.set(
      id,
      slot(
        target.pane,
        confirmed ? undefined : base,
        target.parent,
        target.name,
        target.copy,
        target.within,
        {
          ...(confirmed && { confirmed }),
          ...(result.unanswered && {
            lost: {
              draft: sent,
              ...(confirmed && { reconcile: true as const }),
            },
          }),
        },
      ),
    );
    return result;
  }

  #saved(state: State): Report {
    if (!state.base) return this.#unsure();
    const copy = state.copy;
    return {
      message: this.#texts.save.saved(state.name, false),
      written: {
        base: state.base,
        name: state.name,
        ...(copy && {
          copy: copy.id,
          ...(copy.parent !== null && { parent: copy.parent }),
        }),
      },
    };
  }

  /** Continues from a settled attempt in `state`, whose sent text was `sentText`. */
  async #continue(
    id: string,
    epoch: number,
    state: State,
    draft: Draft,
    sentText: string,
    settled: Report,
    undo = false,
    again = false,
    resumed = false,
    self?: { run: Running | undefined },
  ): Promise<Report> {
    const written = settled.written;
    if (!written) return settled;
    let nextBase = written.base;
    let nextParent = state.parent;
    let nextName = state.name;
    let nextWithin = state.within;
    let copy = state.copy;
    if (written.copy) {
      copy = { id: written.copy, parent: written.parent ?? state.parent };
    }
    if (copy) {
      nextParent = written.copy
        ? (written.parent ?? state.parent)
        : state.parent;
      nextName = written.copy ? written.name : state.name;
      nextWithin = undefined;
      nextBase ??= await holding(
        this.#api,
        copy.id,
        sentText,
        new AbortController().signal,
      ).catch(() => undefined);
    } else if (!nextBase && state.base) {
      nextBase = await holding(
        this.#api,
        state.base.file,
        sentText,
        new AbortController().signal,
      ).catch(() => undefined);
    }
    // Somebody else's changes are in the settled text, so this text does not have them yet.
    const merged = nextBase !== undefined && nextBase.text !== sentText;
    if (!this.#current(id, epoch)) return settled;
    if (!nextBase) {
      const file = copy?.id ?? state.base?.file;
      if (!file) return this.#unsure();
      const target = {
        pane: state.pane,
        parent: nextParent,
        name: nextName,
        within: nextWithin,
        copy,
      };
      const next = {
        ...draft,
        base: { file, etag: "", text: sentText },
        parent: nextParent,
        name: nextName,
        within: nextWithin,
      };
      this.#settleLost(id, epoch, state, target, undefined, {
        file,
        text: sentText,
      });
      const result = await this.#send(id, next, copy, true);
      return this.#result(id, epoch, target, undefined, next, result, {
        file,
        text: sentText,
      });
    }
    const sameText = draft.text === sentText;
    if (sameText) {
      const report = { ...settled, written: { ...written, base: nextBase } };
      this.#learn(
        id,
        epoch,
        state.pane,
        report.written,
        sentText,
        nextParent,
        nextWithin,
        copy,
      );
      return report;
    }
    const target = {
      pane: state.pane,
      parent: nextParent,
      name: nextName,
      within: nextWithin,
      copy,
    };
    this.#settleLost(
      id,
      epoch,
      state,
      target,
      nextBase,
      merged ? { file: nextBase.file, text: sentText } : undefined,
    );
    const sent: Draft = {
      ...draft,
      base: merged
        ? { file: nextBase.file, etag: "", text: sentText }
        : nextBase,
      parent: undo ? null : nextParent,
      name: nextName,
      within: nextWithin,
    };
    const result = await this.#send(id, sent, copy, merged);
    if (undo && !result.written && !result.unsure && !result.later) {
      const takesAccepted = (result.alone ?? result.denied) === true;
      const refused = {
        ...result,
        message: this.#texts.save.undoRefused(
          result.alone
            ? this.#texts.save.undoConflict
            : (result.why ?? result.message),
        ),
        undoRefused: true as const,
        ...(takesAccepted &&
          nextBase.text !== undefined &&
          !(result.alone && nextBase.text === sent.text) && {
            accepted: nextBase,
          }),
      };
      if ((!this.#closing && (!again || resumed)) || result.alone) {
        if (this.#current(id, epoch)) {
          const words = this.#words.get(id);
          const held = this.#drafts.get(id);
          if (
            this.#running.get(id) === self?.run &&
            words?.text === sent.text &&
            held?.text === sent.text
          )
            this.drop(id);
          else {
            if (this.#running.get(id) === self?.run && held?.text === sent.text)
              this.#drafts.delete(id);
            if (words && words.text !== sent.text && takesAccepted)
              this.#words.set(id, { ...words, base: nextBase });
            if (this.#undo.get(id) === sent.text) this.#undo.delete(id);
            void this.#shelf?.write(id);
          }
        }
        return refused;
      }
      if (this.#current(id, epoch)) this.#undo.set(id, sent.text);
      const kept = this.#result(
        id,
        epoch,
        target,
        nextBase,
        sent,
        result,
        merged ? { file: nextBase.file, text: sentText } : undefined,
      );
      void this.#shelf?.write(id);
      return {
        ...kept,
        message: refused.message,
        undoRefused: true,
        retained: true as const,
        ...(takesAccepted &&
          nextBase.text !== undefined && { accepted: nextBase }),
      };
    }
    return this.#result(
      id,
      epoch,
      {
        pane: state.pane,
        parent: nextParent,
        name: nextName,
        within: nextWithin,
        copy,
      },
      nextBase,
      sent,
      result,
      merged ? { file: nextBase.file, text: sentText } : undefined,
    );
  }

  /** Saves `draft`, after an earlier save of the same note. Sent `again`, it may not be the newest text. */
  async save(
    id: string,
    draft: Draft,
    again = false,
    resumed = false,
  ): Promise<Report> {
    if (again && this.#words.has(id)) this.#drafts.set(id, draft);
    else this.hold(id, draft);
    const epoch = this.#epoch.get(id) ?? 0;
    const before = this.#running.get(id);
    const self = { run: undefined as Running | undefined };
    const report = (async () => {
      const previous = await before?.report;
      if (!this.#current(id, epoch)) return this.#unsure();
      let state = this.#states.get(id);
      if (
        state &&
        !same(state.pane, draft.base) &&
        !(state.base?.text !== undefined && same(state.base, draft.base))
      ) {
        this.#states.delete(id);
        state = undefined;
      }
      const refuseUndo = (
        sent: Draft,
        result: Report,
        accepted: Base | undefined,
        settle?: () => Report,
      ): Report => {
        const takesAccepted = (result.alone ?? result.denied) === true;
        const refused: Report = {
          ...result,
          message: this.#texts.save.undoRefused(
            result.alone
              ? this.#texts.save.undoConflict
              : (result.why ?? result.message),
          ),
          undoRefused: true as const,
          ...(takesAccepted &&
            accepted?.text !== undefined &&
            !(result.alone && accepted.text === sent.text) && { accepted }),
        };
        if ((!this.#closing && (!again || resumed)) || result.alone) {
          if (this.#current(id, epoch)) {
            const words = this.#words.get(id);
            const held = this.#drafts.get(id);
            if (
              this.#running.get(id) === self.run &&
              words?.text === sent.text &&
              held?.text === sent.text
            )
              this.drop(id);
            else {
              if (
                this.#running.get(id) === self.run &&
                held?.text === sent.text
              )
                this.#drafts.delete(id);
              if (
                words &&
                words.text !== sent.text &&
                takesAccepted &&
                accepted
              )
                this.#words.set(id, { ...words, base: accepted });
              if (this.#undo.get(id) === sent.text) this.#undo.delete(id);
              void this.#shelf?.write(id);
            }
          }
          return refused;
        }
        if (this.#current(id, epoch)) this.#undo.set(id, sent.text);
        const kept = settle ? settle() : { ...result };
        void this.#shelf?.write(id);
        return {
          ...kept,
          message: refused.message,
          undoRefused: true as const,
          retained: true as const,
          ...(takesAccepted && accepted?.text !== undefined && { accepted }),
        };
      };
      if (state?.lost) {
        const lost = state.lost;
        if (!lost.draft.base) {
          const sent = this.#sent(lost.draft);
          if (tooOld(sent.keys)) {
            this.#aside(
              { id, draft: this.#words.get(id) ?? draft, maybe: true },
              sent,
            );
            return {
              message: this.#texts.save.maybe(titleOf(lost.draft.name)),
              aside: true as const,
            };
          }
        }
        const undo = this.#isUndo(id, draft, state);
        const replay =
          undo && lost.draft.base
            ? { ...lost.draft, parent: null }
            : lost.draft;
        const settled = await this.#send(
          id,
          replay,
          state.copy,
          lost.reconcile === true,
          undo && lost.draft.base !== undefined,
        );
        if (!this.#current(id, epoch)) return settled;
        if (settled.unsure) return settled;
        if (!settled.written) {
          let landed: Base | undefined;
          if (undo && settled.denied && lost.draft.base) {
            landed = await holding(
              this.#api,
              lost.draft.base.file,
              lost.draft.text,
              new AbortController().signal,
            ).catch(() => undefined);
            if (!this.#current(id, epoch)) return settled;
          }
          if (landed) this.#settleLost(id, epoch, state, state, landed);
          else this.#retireLost(id, epoch, state, lost);
          if (undo && !settled.later) return refuseUndo(draft, settled, landed);
          return settled;
        }
        return this.#continue(
          id,
          epoch,
          state,
          draft,
          lost.draft.text,
          settled,
          undo,
          again,
          resumed,
          self,
        );
      }
      if (state?.confirmed) {
        const target: Draft = {
          ...draft,
          base: {
            file: state.confirmed.file,
            etag: "",
            text: state.confirmed.text,
          },
          parent: state.parent,
          name: state.name,
          within: state.within,
        };
        const result = await this.#send(id, target, state.copy, true);
        return this.#result(
          id,
          epoch,
          state,
          undefined,
          target,
          result,
          state.confirmed,
        );
      }
      if (state?.base) {
        const base =
          state.base.text === undefined &&
          previous?.written?.base?.text !== undefined &&
          same(previous.written.base, state.base)
            ? previous.written.base
            : state.base;
        if (base.text === draft.text && this.#undo.get(id) !== draft.text)
          return previous &&
            !previous.written &&
            !previous.unsure &&
            !previous.later
            ? previous
            : this.#saved({ ...state, base });
        const undo =
          this.#undo.get(id) === draft.text ||
          (base.text !== draft.text && this.#isUndo(id, draft, state));
        const sent: Draft = {
          ...draft,
          base,
          parent: undo ? null : state.parent,
          name: state.name,
          within: state.within,
        };
        const result = await this.#send(
          id,
          sent,
          state.copy,
          false,
          undo && base.text === draft.text,
        );
        if (undo && !result.written && !result.unsure && !result.later) {
          return refuseUndo(sent, result, base, () =>
            this.#result(id, epoch, state, base, sent, result),
          );
        }
        return this.#result(id, epoch, state, base, sent, result);
      }
      if (state) this.#states.delete(id);
      const last = previous?.written?.base;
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
      const sameBase = base?.text !== undefined && base.text === draft.text;
      const undo =
        this.#undo.get(id) === draft.text ||
        (base?.text !== undefined &&
          base.text !== draft.text &&
          this.#isUndo(id, draft));
      const sent: Draft = { ...draft, base, ...(undo && { parent: null }) };
      const result = await this.#send(
        id,
        sent,
        undefined,
        false,
        undo && sameBase,
      );
      if (!this.#current(id, epoch)) return result;
      if (result.written) {
        if (
          !this.#learn(
            id,
            epoch,
            draft.base,
            result.written,
            sent.text,
            draft.parent,
            draft.within,
          )
        ) {
          const copy = result.written.copy
            ? {
                id: result.written.copy,
                parent: result.written.parent ?? draft.parent,
              }
            : undefined;
          const file = copy?.id ?? sent.base?.file;
          if (file)
            this.#states.set(
              id,
              slot(
                draft.base,
                undefined,
                copy ? (result.written.parent ?? draft.parent) : draft.parent,
                result.written.name,
                copy,
                copy ? undefined : draft.within,
                { confirmed: { file, text: sent.text } },
              ),
            );
        }
        return result;
      }
      if (undo && !result.unsure && !result.later) {
        return refuseUndo(sent, result, base, () =>
          this.#result(
            id,
            epoch,
            {
              pane: draft.base,
              parent: draft.parent,
              name: draft.name,
              within: draft.within,
            },
            base,
            sent,
            result,
          ),
        );
      }
      if (result.unanswered || sent.base) {
        this.#states.set(
          id,
          slot(
            draft.base,
            sent.base,
            draft.parent,
            draft.name,
            undefined,
            draft.within,
            result.unanswered ? { lost: { draft: sent } } : undefined,
          ),
        );
      }
      return result;
    })().finally(() => {
      this.#sending.delete(id);
    });
    const run: Running = { from: draft.base, text: draft.text, report };
    self.run = run;
    this.#running.set(id, run);
    const { written, unsure: lost } = await report;
    if (this.#running.get(id) === run) this.#running.delete(id);
    if (written && this.#current(id, epoch)) {
      const words = this.#words.get(id);
      if (words?.text === draft.text) this.#words.delete(id);
      else if (words && written.base && !this.#states.has(id)) {
        const { base, copy, name, parent = words.parent } = written;
        // The page may never hear of this version, so the next save goes on from here.
        if (copy) this.#words.set(id, { ...words, base, parent, name });
        else this.#states.set(id, slot(draft.base, base, parent, name));
      }
    }
    void this.#shelf?.write(id);
    if (lost) this.#shelf?.stay();
    if (
      written &&
      this.#current(id, epoch) &&
      this.#drafts.get(id)?.text === draft.text
    ) {
      this.#drafts.delete(id);
    }
    return report;
  }

  /** What was typed into note `id` and could not be saved, once no save is running. */
  async left(id: string): Promise<Draft | undefined> {
    await this.#back;
    await this.#ticks.get(id)?.flush();
    await this.#running.get(id)?.report;
    const draft = this.#drafts.get(id);
    // Its page saves it from now on. An undone text has nothing to save there, only its lost save.
    if (draft && draft.text !== draft.base?.text) this.#returned.delete(id);
    return draft;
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
    while (this.#keeping.size) await Promise.all([...this.#keeping]);
    await Promise.all([...this.#running.values()].map((run) => run.report));
    const ids = new Set([...this.#drafts.keys(), ...this.#words.keys()]);
    for (const id of ids) {
      if (this.#gone.has(id)) {
        await this.#shelf?.before(id);
        continue;
      }
      const words = this.#words.get(id);
      const latest = (() => {
        if (words === undefined) return this.#drafts.get(id);
        if (words.base === undefined) return words;
        if (words.text !== words.base.text) return words;
        if (this.unsettled(id, words.text, words.base)) return words;
        return this.#drafts.get(id);
      })();
      if (latest && this.#undo.get(id) !== latest.text)
        await this.save(id, latest, true);
    }
    return !this.waiting;
  }
}
