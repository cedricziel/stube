/**
 * Imports an exported library (change `photos-library-import`, design D6 to D11): reads it, looks up
 * what Stube has, and after the person agreed creates private files with their details beside them
 * and fills the person's own albums. It lives in module scope, so it goes on when Photos is closed.
 */
import { type ApiAccess, type ProgressState, ProblemError } from "@stube/sdk";
import { blake3Hex, INSUFFICIENT_STORAGE, send, transient } from "@stube/upload";
import { listEvery, LIST_PAGE, retriesWithSameKey } from "./albums.ts";
import { type ExportAlbum, type ExportItem, type Line, readExport } from "./library-export.ts";
import { readSelection, TooManyEntries } from "./library-source.ts";
import { homeRoot, inSessionHousehold } from "./upload-destination.ts";

export type Phase = "choose" | "reading" | "checking" | "ready" | "running" | "stopped" | "finished";
type Outcome = "waiting" | "imported" | "known" | "copy" | "files" | "failed";

export interface AlbumView {
  readonly title: string;
  readonly count: number;
  /** The person has a private album of this title; it is added to. */
  readonly existing: boolean;
  readonly note: string | null;
}

/** One entry of the selection in the receipt. */
export interface ReceiptLine {
  readonly path: string;
  readonly result: string;
  readonly note: string;
}

export interface Summary {
  readonly photos: number;
  readonly videos: number;
  /** Pictures and videos Photos cannot show. */
  readonly others: number;
  readonly known: number;
  readonly copies: number;
  readonly fresh: number;
  readonly freshBytes: number;
  readonly archived: number;
  readonly trash: number;
  readonly leftOut: number;
  readonly entries: number;
  readonly albums: readonly AlbumView[];
  readonly attention: readonly {
    readonly path: string;
    readonly note: string;
  }[];
}

export interface ImportView {
  readonly phase: Phase;
  /** From 0 to 1; null while it cannot be told. */
  readonly fraction: number | null;
  readonly done: number;
  readonly total: number;
  /** Why it stopped or could not start. */
  readonly reason: string | null;
  readonly summary: Summary | null;
  /** Something is left that another try may finish. */
  readonly unfinished: boolean;
}

export interface ImportHost {
  readonly api: ApiAccess;
  readonly household: string;
  progress(taskId: string, state: ProgressState | null): void;
}

export interface ImportOptions {
  readonly hash: (file: File, signal: AbortSignal) => Promise<string | null>;
  readonly now?: () => number;
  readonly pause?: (ms: number, signal: AbortSignal) => Promise<void>;
}

interface Row {
  readonly item: ExportItem;
  readonly inAlbum: boolean;
  hash: string | null;
  outcome: Outcome;
  note: string | null;
  /** Why the last try failed. */
  failure: string | null;
}

/** Rows with the same bytes: one file. The first is the one that is stored. */
interface Group {
  readonly hash: string;
  readonly rows: Row[];
  uploadKey: string;
  location: string | null;
  stored: boolean;
  sent: number;
}

interface Album {
  readonly plan: ExportAlbum;
  /** What Photos can show of its folder. */
  readonly rows: readonly Row[];
  existing: boolean;
  id: string | null;
  filled: boolean;
  note: string | null;
}

const TASK = "photos-library-import";
const PARALLEL = 3;
const LOOKUP_MAX = 1000;
const TRIES = 6;
const SWITCHED = "You switched to another account or household. Reload this page, then choose the export again.";
/** Ends the run: going on would fail the same way or do harm. */
class Halt extends Error {}
/** The export's own file cannot be read; the others can. */
class Unreadable extends Error {}

const sleep = (ms: number, signal: AbortSignal): Promise<void> =>
  new Promise((resolve, reject) => {
    const abort = (): void => {
      clearTimeout(timer);
      reject(signal.reason as Error);
    };
    const timer = setTimeout(() => {
      signal.removeEventListener("abort", abort);
      resolve();
    }, ms);
    signal.addEventListener("abort", abort, { once: true });
  });

const isFull = (error: unknown): boolean => error instanceof ProblemError && error.type === INSUFFICIENT_STORAGE;

function why(error: unknown): string {
  if (error instanceof Halt || error instanceof Unreadable) return error.message;
  if (error instanceof TooManyEntries) return "This selection has too many files. Choose fewer parts at a time.";
  if (!(error instanceof ProblemError)) return "The connection was lost";
  if (isFull(error)) return "Your Stube storage is full. Free up space, then continue.";
  return error.status === 413 ? "Too large for this Stube server" : error.title;
}

/** In the order the receipt counts them. */
export const RESULT: Readonly<Record<Outcome | Line["outcome"], string>> = {
  imported: "Imported",
  known: "Already in Stube",
  copy: "Same as another item",
  files: "Kept in Files",
  waiting: "Not imported yet",
  failed: "Not imported",
  details: "Details",
  trash: "Left out",
  other: "Left out",
  refused: "Refused",
};

export class LibraryImport {
  readonly #options: ImportOptions;
  #host: ImportHost | null = null;
  #phase: Phase = "choose";
  #reason: string | null = null;
  #controller = new AbortController();
  #home: string | null = null;
  #rows: Row[] = [];
  #groups: Group[] = [];
  #albums: Album[] = [];
  #lines: readonly Line[] = [];
  #assets = new Map<string, string>();
  #count = { done: 0, total: 0, fraction: null as number | null };
  #view: ImportView | null = null;
  readonly #listeners = new Set<() => void>();
  readonly #landed = new Set<() => void>();

  constructor(options: ImportOptions) {
    this.#options = options;
  }

  attach(host: ImportHost): void {
    this.#host = host;
  }

  subscribe(cb: () => void): () => void {
    this.#listeners.add(cb);
    return () => this.#listeners.delete(cb);
  }

  /** Tells when imported photos have appeared in the library or in an album. */
  onLanded(cb: () => void): () => void {
    this.#landed.add(cb);
    return () => this.#landed.delete(cb);
  }

  get busy(): boolean {
    return ["reading", "checking", "running"].includes(this.#phase);
  }

  get view(): ImportView {
    this.#view ??= {
      phase: this.#phase,
      ...this.#count,
      reason: this.#reason,
      summary: ["ready", "running", "stopped", "finished"].includes(this.#phase) ? this.#summary() : null,
      unfinished:
        this.#rows.some((row) => row.outcome === "waiting" || (row.outcome === "failed" && row.item.source.size > 0)) ||
        this.#albums.some((album) => !album.filled),
    };
    return this.#view;
  }

  #summary(): Summary {
    const rows = this.#rows;
    const count = (test: (row: Row) => boolean): number => rows.filter(test).length;
    const fresh = this.#groups.filter((group) => !group.stored);
    const lines = (outcome: Line["outcome"]): number => this.#lines.filter((l) => l.outcome === outcome).length;
    return {
      photos: count((row) => row.item.kind === "photo"),
      videos: count((row) => row.item.kind === "video"),
      others: count((row) => row.item.kind === "other"),
      known: count((row) => row.outcome === "known"),
      copies: count((row) => row.outcome === "copy"),
      fresh: fresh.length,
      freshBytes: fresh.reduce((sum, group) => sum + (group.rows[0]?.item.source.size ?? 0), 0),
      archived: count((row) => row.item.archived),
      trash: lines("trash"),
      leftOut: lines("other"),
      entries: rows.length + this.#lines.length,
      albums: this.#albums.map((album) => ({
        title: album.plan.title,
        count: new Set(album.rows.map((row) => row.hash ?? row)).size,
        existing: album.existing,
        note: album.note,
      })),
      attention: [
        ...rows.flatMap((row) => {
          const note = row.failure ?? row.note;
          return note ? [{ path: row.item.source.path, note }] : [];
        }),
        ...this.#lines.flatMap(({ path, outcome, note }) => (note && outcome !== "trash" ? [{ path, note }] : [])),
      ],
    };
  }

  /** One line per entry of the selection. */
  receipt(): readonly ReceiptLine[] {
    const missing = new Set(this.#groups.filter((group) => !group.stored).map((group) => group.hash));
    return [
      ...this.#rows.map((row) => ({
        path: row.item.source.path,
        result: RESULT[row.outcome === "copy" && missing.has(row.hash ?? "") ? "waiting" : row.outcome],
        note: row.failure ?? row.note ?? "",
      })),
      ...this.#lines.map((line) => ({
        path: line.path,
        result: RESULT[line.outcome],
        note: line.note ?? "",
      })),
    ];
  }

  stop(): void {
    this.#controller.abort();
  }

  /** Forgets the export. What was imported stays. */
  reset(): void {
    this.stop();
    this.#rows = [];
    this.#groups = [];
    this.#albums = [];
    this.#lines = [];
    this.#assets.clear();
    this.#to("choose");
  }

  /** Reads the chosen files and looks up what Stube has. Nothing is stored. */
  async choose(files: readonly File[]): Promise<void> {
    const host = this.#host;
    if (!host || this.busy || files.length === 0) return;
    this.reset();
    const { signal } = (this.#controller = new AbortController());
    this.#to("reading");
    try {
      const { api, household } = host;
      this.#home = (await homeRoot(api, signal)) ?? null;
      // Read after the home space, so a switch between the two is seen.
      if (!this.#home || !(await inSessionHousehold(api, household, signal))) throw new Halt(SWITCHED);
      const found = await readExport(await readSelection(files, signal), signal, (done, total) => {
        this.#progress(done, total, done / total);
      });
      const albums = new Set(found.albums.map((album) => album.folder));
      this.#lines = found.lines;
      this.#rows = found.items.map((item) => ({
        item,
        inAlbum: albums.has(item.folder),
        hash: null,
        outcome: "waiting",
        note: item.note,
        failure: null,
      }));
      const shown = new Map<string, Row[]>(found.albums.map((album) => [album.folder, []]));
      for (const row of this.#rows) if (row.item.kind !== "other") shown.get(row.item.folder)?.push(row);
      this.#albums = found.albums.map((plan) => ({
        plan,
        rows: shown.get(plan.folder) ?? [],
        existing: false,
        id: null,
        filled: false,
        note: null,
      }));
      if (this.#rows.length === 0) throw new Halt("There are no photos or videos in this selection.");
      this.#to("checking");
      await this.#check(api, signal);
      this.#to("ready");
    } catch (error) {
      this.#to("choose", signal.aborted ? null : why(error));
    }
  }

  async #check(api: ApiAccess, signal: AbortSignal): Promise<void> {
    const total = this.#rows.reduce((sum, row) => sum + row.item.source.size, 0);
    let [done, read] = [0, 0];
    await this.#each(this.#rows, async (row) => {
      await this.#hash(row, signal).catch((error: unknown) => {
        signal.throwIfAborted();
        row.outcome = "failed";
        row.failure = why(error);
      });
      done += 1;
      read += row.item.source.size;
      this.#progress(done, this.#rows.length, total === 0 ? 1 : read / total);
    });
    this.#group();
    await this.#sameHome(api, signal);
    await this.#lookUp(
      api,
      this.#groups.map((group) => group.hash),
      signal,
    );
    for (const group of this.#groups) {
      if (!this.#assets.has(group.hash)) continue;
      group.stored = true;
      for (const row of group.rows) row.outcome = "known";
    }
    const own = new Set((await this.#own(api, signal)).map((album) => album.title));
    for (const album of this.#albums) album.existing = own.has(album.plan.title);
  }

  async #hash(row: Row, signal: AbortSignal): Promise<void> {
    if (row.item.source.size === 0) throw new Unreadable("This file is empty");
    const file = await this.#read(row.item, signal);
    row.hash = (await this.#options.hash(file, signal)) ?? (await blake3Hex(file));
  }

  async #read(item: ExportItem, signal: AbortSignal): Promise<File> {
    try {
      return new File([await item.source.open(signal)], item.name);
    } catch {
      signal.throwIfAborted();
      throw new Unreadable("This file could not be read");
    }
  }

  /** Puts rows with the same bytes together; the one outside the albums is stored. */
  #group(): void {
    const groups = new Map(this.#groups.map((group) => [group.hash, group]));
    const rows = [...this.#rows].sort((a, b) => Number(a.inAlbum) - Number(b.inAlbum));
    for (const row of rows) {
      if (!row.hash) continue;
      const group = groups.get(row.hash);
      if (group?.rows.includes(row)) continue;
      if (group) {
        group.rows.push(row);
        row.outcome = group.stored && group.rows[0]?.outcome === "known" ? "known" : "copy";
      } else
        groups.set(row.hash, {
          hash: row.hash,
          rows: [row],
          uploadKey: `"${crypto.randomUUID()}"`,
          location: null,
          stored: false,
          sent: 0,
        });
    }
    this.#groups = [...groups.values()];
    for (const { rows: same } of this.#groups)
      // The bytes are the same picture, so its details in another folder are its own.
      if (same.some((row) => row.item.details))
        for (const row of same) if (!row.item.details && row.item.kind !== "other") row.note = null;
  }

  /** Tries again after a break, a busy server or a rate limit. */
  async #persist<T>(ask: () => Promise<T>, signal: AbortSignal): Promise<T> {
    for (let attempt = 1; ; attempt += 1) {
      signal.throwIfAborted();
      try {
        return await ask();
      } catch (error) {
        signal.throwIfAborted();
        if (attempt >= TRIES || !(transient(error) || retriesWithSameKey(error)) || isFull(error)) throw error;
        await (this.#options.pause ?? sleep)(Math.min(30_000, 500 * 2 ** attempt), signal);
      }
    }
  }

  async #lookUp(api: ApiAccess, hashes: readonly string[], signal: AbortSignal): Promise<void> {
    for (let at = 0; at < hashes.length; at += LOOKUP_MAX) {
      const response = await this.#persist(
        () =>
          send(api, "/api/photos/v1/assets/lookup", {
            method: "POST",
            headers: { "content-type": "application/json" },
            body: JSON.stringify({ blake3: hashes.slice(at, at + LOOKUP_MAX) }),
            signal,
          }),
        signal,
      );
      const { found } = (await response.json()) as {
        found: Record<string, string>;
      };
      for (const [hash, asset] of Object.entries(found)) this.#assets.set(hash, asset);
    }
  }

  /** The person's albums that nobody else can open, as far as the list says. */
  async #own(api: ApiAccess, signal: AbortSignal): Promise<{ id: string; title: string }[]> {
    const own = await this.#persist(() => listEvery(api, signal, "owned", LIST_PAGE), signal);
    return own.filter((album) => !album.shared).map(({ id, title }) => ({ id, title: title.normalize() }));
  }

  /** Refuses to go on in another household or account than the one the export was chosen in. */
  async #sameHome(api: ApiAccess, signal: AbortSignal): Promise<void> {
    if ((await this.#persist(() => homeRoot(api, signal), signal)) !== this.#home) throw new Halt(SWITCHED);
  }

  /** Runs `work` for all, a few at a time. The first error ends it once those running are over. */
  async #each<T>(all: readonly T[], work: (one: T) => Promise<void>): Promise<void> {
    let next = 0;
    const failures: unknown[] = [];
    const run = async (): Promise<void> => {
      while (next < all.length && failures.length === 0) {
        const one = all[next++];
        try {
          this.#controller.signal.throwIfAborted();
          if (one !== undefined) await work(one);
        } catch (error) {
          failures.push(error);
        }
      }
    };
    await Promise.all(Array.from({ length: PARALLEL }, run));
    if (failures.length > 0) throw failures[0];
  }

  #progress(done: number, total: number, fraction: number | null): void {
    this.#count = { done, total, fraction };
    this.#changed();
  }

  #to(phase: Phase, reason: string | null = null): void {
    this.#phase = phase;
    this.#reason = reason;
    this.#progress(0, 0, null);
  }

  #changed(): void {
    this.#view = null;
    this.#host?.progress(
      TASK,
      this.#phase === "running"
        ? {
            label: "Importing a library",
            done: this.#count.done,
            total: this.#count.total,
          }
        : null,
    );
    for (const cb of this.#listeners) cb();
  }
}
