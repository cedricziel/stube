/**
 * Writes what the desk holds to the device until the server has it, and brings it back after a
 * page ended (`files-offline-notes`, "Keep unsaved text on the device").
 */
import type { ModuleContext } from "@stube/sdk";
import {
  type Base,
  type Keys,
  keysOf,
  newKeysOf,
  tooOld,
} from "../note-save.ts";
import { find } from "./began.ts";
import type { Draft } from "./desk.ts";
import {
  type Attempt,
  type Began,
  hashOf,
  Kept,
  type KeptText,
} from "./kept.ts";

/** A save that may have reached the server. */
export interface Sent {
  /** Without a base it makes a new note. */
  readonly draft: Draft;
  readonly keys: Keys;
  readonly reconcile?: true | undefined;
}
/** The newest text of a note, and the save before it that has no answer yet. */
export interface Held {
  readonly draft: Draft;
  readonly sent?: Sent | undefined;
  /** The text is an undo of an accepted version. */
  readonly undo?: true | undefined;
}
interface Back {
  readonly held: Held;
  /** The person cannot open the note any more. */
  readonly gone?: true;
  /** The new note may be there already, and sending it again could make a second one. */
  readonly maybe?: true;
}

/** Typing is written once it stops for this long. */
const REST_MS = 300;
/** Storage that hangs holds a save up no longer than this. */
const PATIENCE_MS = 1000;

export class Shelf {
  readonly #tell: (keeps: boolean) => void;
  #keeps = false;
  readonly #ctx: Pick<ModuleContext, "api" | "signal">;
  readonly #kept: Promise<Kept | undefined>;
  readonly #records = new Map<string, string>();
  /** The records that are on the device. */
  readonly #there = new Set<string>();
  /** Those whose newest text is on the device. */
  readonly #safe = new Set<string>();
  readonly #lines = new Map<string, Promise<void>>();
  readonly #timers = new Map<string, ReturnType<typeof setTimeout>>();
  readonly #hashes = new WeakMap<Base, Promise<string>>();
  #held: (id: string) => Held | undefined = () => undefined;
  #closed = false;
  #asked = false;

  /** `tell` hears whether the browser keeps text that is not saved. */
  constructor(
    ctx: Pick<ModuleContext, "api" | "session" | "signal">,
    tell: (keeps: boolean) => void,
  ) {
    this.#ctx = ctx;
    this.#tell = tell;
    this.#kept = Kept.open(ctx.session, ctx.signal);
    void this.#kept.then((kept) => {
      this.#told(kept !== undefined);
    });
  }

  #told(keeps: boolean): void {
    this.#keeps = keeps;
    this.#tell(keeps);
  }

  /** `held` says what should be on the device for a note. It is asked again for each write. */
  from(held: (id: string) => Held | undefined): void {
    this.#held = held;
  }

  /** Whether the text of note `id` outlives the page as it is now. */
  has(id: string): boolean {
    return this.#safe.has(id) && !this.#timers.has(id);
  }

  typed(id: string): void {
    clearTimeout(this.#timers.get(id));
    this.#timers.set(
      id,
      setTimeout(() => void this.write(id), REST_MS),
    );
  }

  /** Brings the device up to date, one write after the other. */
  write(id: string): Promise<void> {
    clearTimeout(this.#timers.get(id));
    this.#timers.delete(id);
    const line = (this.#lines.get(id) ?? Promise.resolve()).then(() =>
      this.#write(id),
    );
    this.#lines.set(id, line);
    return line;
  }

  /** The same, for a save that waits for it. */
  async before(id: string): Promise<void> {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const enough = new Promise<void>((done) => {
      timer = setTimeout(done, PATIENCE_MS);
    });
    await Promise.race([this.write(id), enough]);
    clearTimeout(timer);
  }

  /** Asks the browser once not to clear its storage by itself. */
  stay(): void {
    if (this.#asked || !this.#keeps) return;
    this.#asked = true;
    void navigator.storage.persist().catch(() => undefined);
  }

  /** The person's texts that no window has. `later`, notes may be open here with a text of their own. */
  async back(later = false): Promise<(Back & { readonly id: string })[]> {
    const kept = await this.#kept;
    const found = await Promise.all(
      ((await kept?.take()) ?? []).map((one) => this.#find(one.id, one.text)),
    );
    return found.flatMap((one) => {
      if (!one) return [];
      const file = one.held.draft.base?.file;
      // A second text of the same note is saved as if from another window.
      const id =
        later || one.gone || !file || this.#records.has(file)
          ? one.record
          : file;
      this.#records.set(id, one.record);
      this.#there.add(id);
      this.#safe.add(id);
      return [{ ...one, id }];
    });
  }

  /** Lets the next window have the texts. */
  async close(): Promise<void> {
    await Promise.all([...this.#timers.keys()].map((id) => this.write(id)));
    await Promise.all(this.#lines.values());
    this.#closed = true;
    await (await this.#kept)?.close();
  }

  async #write(id: string): Promise<void> {
    const kept = await this.#kept;
    if (!kept || this.#closed) return;
    const held = this.#held(id);
    this.#safe.delete(id);
    const record = this.#records.get(id) ?? crypto.randomUUID();
    if (!held) {
      if (this.#there.delete(id)) await kept.drop(record);
      return;
    }
    this.#records.set(id, record);
    this.#there.add(id);
    const safe = await kept.put(record, await this.#text(record, held));
    if (safe) this.#safe.add(id);
    this.#told(safe);
  }

  async #text(record: string, { draft, sent, undo }: Held): Promise<KeptText> {
    const { book, parent, within, name, text, base } = draft;
    return {
      note: base?.file ?? record,
      book,
      parent,
      within,
      name,
      text,
      ...(undo && { undo: true }),
      base: base && (await this.#began(base)),
      ...(sent && {
        attempt: {
          text: sent.draft.text,
          name: sent.draft.name,
          parent: sent.draft.parent,
          within: sent.draft.within,
          base: sent.draft.base && (await this.#began(sent.draft.base)),
          reconcile: sent.reconcile,
          ...sent.keys,
        },
      }),
    };
  }

  async #began(base: Base): Promise<Began> {
    const { file, etag, text } = base;
    if (text === undefined) return { file, etag };
    const hash = this.#hashes.get(base) ?? hashOf(text);
    this.#hashes.set(base, hash);
    return { file, etag, hash: await hash };
  }

  async #find(
    record: string,
    kept: KeptText,
  ): Promise<(Back & { record: string }) | undefined> {
    const { attempt, book, parent, within, name, text } = kept;
    const began = attempt?.base ?? kept.base;
    const makes =
      attempt && !attempt.base ? this.#makes(book, attempt) : undefined;
    if (!began) {
      const held: Held = {
        draft: { base: undefined, book, parent, within, name, text },
        sent: makes,
      };
      return {
        record,
        held,
        ...(makes && tooOld(makes.keys) && { maybe: true }),
      };
    }
    const found = await find(this.#ctx.api, text, began, this.#ctx.signal);
    if (found.kind === "saved" && !attempt?.base && !kept.undo) {
      await (await this.#kept)?.drop(record);
      return undefined;
    }
    const { file, etag } = began;
    // Without an answer the version it began from is still safe to name: a newer one refuses it.
    const base = found.kind === "goes-on" ? found.base : { file, etag };
    const draft = { base, book, parent, name, text };
    const undo = kept.undo && { undo: true as const };
    if (found.kind === "no-access")
      return { record, held: { draft, sent: makes, ...undo }, gone: true };
    if (!attempt?.base) return { record, held: { draft, ...undo } };
    // The server knows this very request by its key, so its version stays as it was sent.
    const sent = {
      draft: {
        ...draft,
        base: { ...base, etag },
        parent: attempt.parent,
        name: attempt.name,
        text: attempt.text,
      },
      keys: { key: attempt.key, copyKey: attempt.copyKey },
      reconcile: attempt.reconcile,
    };
    keysOf({ ...sent.draft, reconcile: sent.reconcile }, sent.keys);
    return {
      record,
      held: { draft: { ...draft, base: sent.draft.base }, sent, ...undo },
    };
  }

  /** The request for a new note, which the server knows by its key. */
  #makes(
    book: string,
    { parent, within, name, text, key, copyKey, at }: Attempt,
  ): Sent {
    const draft: Draft = { base: undefined, book, parent, within, name, text };
    return { draft, keys: newKeysOf(draft, { key, copyKey, at }) };
  }
}
