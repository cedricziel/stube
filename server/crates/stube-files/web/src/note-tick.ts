/**
 * Ticks the checkboxes of an open note (notes-daily-use design D5). A tick changes one character,
 * is saved over the version that was read, and never makes a separate file.
 */
import type { ApiAccess } from "@stube/sdk";
import { SvelteMap } from "svelte/reactivity";
import { readNote as parse } from "./note-read.ts";
import { type Base, exact, type Report, readNote, save } from "./note-save.ts";
import type { NotePart } from "./note-tree.ts";

/** Ticks made within this time of each other are one version of the note. */
const TOGETHER_MS = 2000;
/** How often a note that others keep changing is read again for one save. */
const TRIES = 4;

/** The version a note's page shows, with its text. */
export type Read = Base & { readonly text: string };
/** What each checkbox should be, by the place of its sign in the text. */
type Signs = ReadonlyMap<number, boolean>;

const isDone = (text: string, at: number): boolean => /x/i.test(text[at] ?? "");

/** `text` with these signs; one that says the same already stays as typed. */
export function signed(text: string, signs: Signs): string {
  let next = text;
  for (const [at, done] of signs)
    if (isDone(next, at) !== done) next = next.slice(0, at) + (done ? "x" : " ") + next.slice(at + 1);
  return next;
}

/** The places of the signs that can be changed. */
export function spots(parts: readonly NotePart[], into = new Set<number>()): Set<number> {
  for (const part of parts) {
    if (part.is === "li" && part.at !== undefined) into.add(part.at);
    if ("parts" in part) spots(part.parts, into);
  }
  return into;
}

/** The line around `at`, whatever its sign says. */
function lineOf(text: string, at: number): string {
  const end = text.indexOf("\n", at);
  const start = text.lastIndexOf("\n", at) + 1;
  return `${text.slice(start, at)} ${text.slice(at + 1, end < 0 ? undefined : end)}`.replace(/\r$/, "");
}

/** The place of each line that holds a checkbox; null when there are several alike. */
function linesOf(text: string, places: ReadonlySet<number>): Map<string, number | null> {
  const lines = new Map<string, number | null>();
  for (const at of places) {
    const line = lineOf(text, at);
    lines.set(line, lines.has(line) ? null : at);
  }
  return lines;
}

export type FailureKind = "refused" | "unsure" | "later" | "changed";
/** Why ticks went back, and whether the page should try again by itself. */
export interface Failure {
  readonly why: string;
  readonly kind: FailureKind;
}

interface Page {
  /** The note's text is this version now. `parts` is set when other text has to be shown. */
  show: (base: Read, parts?: readonly NotePart[] | null) => void;
  /** Tells the person why a tick went back. */
  say: (words: string, failure?: Failure) => void;
  /** Ticks went back, so the text is `text` again. */
  back?: ((text: string, failure?: Failure) => void) | undefined;
}

export class Ticks {
  readonly #api: ApiAccess;
  readonly #name: string;
  readonly #page: Page;
  #base: Read;
  /** Unset until a change of someone else asks for them, where the page has no parts. */
  #places: ReadonlySet<number> | undefined;
  /** What the page shows where it may differ from the parts it was drawn from. */
  readonly #shown = new SvelteMap<number, boolean>();
  /** Ticks the server has not confirmed. */
  readonly #open = new SvelteMap<number, boolean>();
  #timer: ReturnType<typeof setTimeout> | undefined;
  #running = Promise.resolve<Failure | undefined>(undefined);

  constructor(api: ApiAccess, name: string, base: Read, parts: readonly NotePart[] | undefined, page: Page) {
    this.#api = api;
    this.#name = name;
    this.#base = base;
    this.#places = parts && spots(parts);
    this.#page = page;
  }

  /** Whether a tick is not confirmed yet. */
  get waiting(): boolean {
    return this.#open.size > 0;
  }

  /** The version of the note that is saved. */
  get base(): Read {
    return this.#base;
  }

  /** The note with every tick made so far. */
  get text(): string {
    return signed(this.#base.text, this.#open);
  }

  /** What the checkbox at `at` shows; `done` is what it was drawn with. */
  of(at: number, done: boolean): boolean {
    return this.#shown.get(at) ?? done;
  }

  set(at: number, done: boolean): void {
    this.#shown.set(at, done);
    this.#open.set(at, done);
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.flush(), TOGETHER_MS);
  }

  /** Saves what is ticked now. Resolves once that is saved, or with why it went back. */
  flush(): Promise<Failure | undefined> {
    clearTimeout(this.#timer);
    const next = this.#running.then((last) => (this.waiting ? this.#save() : last));
    this.#running = next;
    return next;
  }

  async #save(): Promise<Failure | undefined> {
    for (let tries = 0; tries < TRIES; tries++) {
      const sent = new Map(this.#open);
      const text = signed(this.#base.text, sent);
      if (text === this.#base.text) {
        this.#settle(sent);
        return undefined;
      }
      const report = await this.#send(text);
      if (report.written?.base) {
        this.#base = { ...report.written.base, text };
        this.#settle(sent);
        this.#page.show(this.#base);
        return undefined;
      }
      // Someone else changed the note, or its new version is not known: go on from what it is now.
      let failure: Failure | undefined;
      if (report.written || report.alone) {
        const why = await this.#renew();
        if (why !== undefined) failure = { why, kind: "changed" };
      } else if (report.why !== undefined) {
        failure = {
          why: report.why,
          kind: report.unsure ? "unsure" : report.later ? "later" : "refused",
        };
      }
      if (failure) {
        this.#takeBack(sent, failure);
        return failure;
      }
    }
    const failure: Failure = { why: `${this.#name} keeps changing.`, kind: "changed" };
    this.#takeBack(this.#open, failure);
    return failure;
  }

  async #send(text: string): Promise<Report> {
    // Without a folder a conflict is only reported, and no file is put beside the note.
    const request = { base: this.#base, parent: null, name: this.#name, text };
    const report = await save(this.#api, request);
    // The answer may be lost and the change made. The second try has the same key.
    return report.unsure ? save(this.#api, request) : report;
  }

  /** Shows the note as it is now with the ticks whose line is still there; or says why not. */
  async #renew(): Promise<string | undefined> {
    const signal = new AbortController().signal;
    let text: string | undefined;
    let etag: string | null | undefined;
    try {
      const found = await readNote(this.#api, this.#base.file, signal);
      text = found ? exact(found.bytes) : undefined;
      etag = found?.etag;
    } catch {
      return `${this.#name} changed meanwhile and could not be read again.`;
    }
    if (text === undefined || !etag) return `${this.#name} changed meanwhile and can't be shown as a note any more.`;
    const parts = await parse(text, signal);
    const places = spots(parts ?? []);
    this.#places ??= spots((await parse(this.#base.text, signal)) ?? []);
    const before = linesOf(this.#base.text, this.#places);
    const now = linesOf(text, places);
    const kept = new Map<number, boolean>();
    let gone = 0;
    for (const [at, done] of this.#open) {
      const line = lineOf(this.#base.text, at);
      const next = before.get(line) === at ? now.get(line) : undefined;
      if (next === undefined || next === null) gone += 1;
      else kept.set(next, done);
    }
    this.#base = { file: this.#base.file, etag, text };
    this.#places = places;
    for (const signs of [this.#shown, this.#open]) {
      signs.clear();
      for (const [at, done] of kept) signs.set(at, done);
    }
    this.#page.show(this.#base, parts);
    if (gone) this.#page.say(`${this.#name} was changed meanwhile, so ${not(gone)} This is the note as it is now.`);
    return undefined;
  }

  /** These are in the file. A checkbox that was changed again since is not. */
  #settle(sent: Signs): void {
    for (const [at, done] of sent) if (this.#open.get(at) === done) this.#open.delete(at);
  }

  #takeBack(sent: Signs, failure: Failure): void {
    const count = sent.size;
    for (const [at, done] of [...sent])
      if (this.#open.get(at) === done) {
        this.#open.delete(at);
        this.#shown.set(at, isDone(this.#base.text, at));
      }
    this.#page.back?.(this.text, failure);
    this.#page.say(
      `${failure.why} ${count === 1 ? "Your tick was" : "Your ticks were"} not saved.`,
      failure,
    );
  }
}

const not = (count: number): string =>
  count === 1 ? "one tick was not saved." : `${String(count)} ticks were not saved.`;
