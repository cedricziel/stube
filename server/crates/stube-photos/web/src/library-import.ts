/**
 * Imports an exported library (change `photos-library-import`, design D6 to D11): reads it, looks up
 * what Stube has, and after the person agreed creates private files with their details beside them
 * and fills the person's own albums. It lives in module scope, so it goes on when Photos is closed.
 */
import { type ApiAccess, type ProgressState, ProblemError } from "@stube/sdk";
import {
  appendAll,
  blake3Hex,
  INSUFFICIENT_STORAGE,
  startUpload,
  transient,
  uploadOffset,
} from "@stube/upload";
import { clientOf, idempotent, type Schemas } from "./client.ts";
import {
  addToAlbum,
  ADD_LIMIT,
  createAlbum,
  listEvery,
  LIST_PAGE,
  retriesWithSameKey,
} from "./albums.ts";
import {
  fileName,
  type Folder,
  importFolder,
  isSignedOut,
  listNames,
  nameKey,
  NotPrivate,
  privateFolder,
  xmpBeside,
} from "./library-destination.ts";
import {
  type ExportAlbum,
  type ExportItem,
  type Line,
  NO_PICTURE,
  readExport,
  speaks,
  UNREAD,
  UNSURE,
  xmpFor,
} from "./library-export.ts";
import { readSelection, TooManyEntries } from "./library-source.ts";
import {
  type Copy,
  findCopies,
  isSeen,
  type NoCopy,
} from "./library-stored.ts";
import {
  granted,
  homeRoot,
  inSessionHousehold,
  NAME_CONFLICT,
} from "./upload-destination.ts";
import { NOTES } from "./library-notes.ts";

export type Phase =
  | "choose"
  | "reading"
  | "checking"
  | "ready"
  | "running"
  | "stopped"
  | "finished";
type Outcome =
  "waiting" | "imported" | "known" | "detailed" | "copy" | "files" | "failed";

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
  /** Known ones that get a file with their details. */
  readonly detailing: number;
  /** Known ones whose details from the export are not in Stube. */
  readonly undetailed: number;
  /** Already visible to the person, but not in their own space: they get their own copy. */
  readonly shared: number;
  readonly copies: number;
  readonly fresh: number;
  readonly freshBytes: number;
  readonly archived: number;
  readonly trash: number;
  readonly leftOut: number;
  readonly entries: number;
  /** Parts that could not be read: nobody knows what is missing. */
  readonly unreadable: readonly string[];
  /** Parts that the numbers of the others say there must be. */
  readonly missing: readonly string[];
  /** Files of the export that are not imported and should be. */
  readonly refused: number;
  /** Details whose picture is not in the selection. */
  readonly orphans: number;
  /** Files with details or an album title that could not be read. */
  readonly broken: number;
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
  /** Null while reading and importing: it counts every file, and progress is told for every chunk. */
  readonly summary: Summary | null;
  /** Something is left that another try may finish. */
  readonly unfinished: boolean;
  /** The export is read, and `again` can look up the rest. */
  readonly again: boolean;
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
  /** What became of the details. "without" has a reason in its row. */
  details: "open" | "there" | "without";
  /** Where they go, once that is known. */
  copy: Copy | null;
}

/** The details of a group as an XMP file. */
interface Notes {
  readonly row: Row;
  readonly xmp: Blob;
  readonly hash: string;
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
const CHUNK = 8 * 1024 * 1024;
const LOOKUP_MAX = 1000;
const TRIES = 6;
/** How often another import may take the name first: once for each name, and for its XMP file. */
const NAME_TRIES = 6;
/** How long nothing new may appear in Photos before the albums are filled without the rest. */
const QUIET = 3 * 60_000;
const SWITCHED = NOTES.switched;
const SHARED = NOTES.shared;
const SIGNED_OUT = NOTES.signedOut;
const LATE = NOTES.late;
const OTHER_XMP = NOTES.otherXmp;
const NO_DETAILS: Readonly<Record<NoCopy, string>> = {
  gone: NOTES.gone,
  clip: NOTES.clip,
  changed: NOTES.changed,
  seen: NOTES.seen,
  unanswered: NOTES.unanswered,
};
const OWN_DATE = NOTES.ownDate;
const VIDEO_DATE = NOTES.videoDate;
const DAY = 86_400_000;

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

const isFull = (error: unknown): boolean =>
  error instanceof ProblemError && error.type === INSUFFICIENT_STORAGE;
const fullNote = (error: ProblemError): string => {
  const scope = error.extensions["scope"];
  if (scope === "household") return NOTES.fullHousehold;
  return scope === "instance" ? NOTES.fullInstance : NOTES.full;
};
function why(error: unknown): string {
  if (error instanceof Halt || error instanceof Unreadable)
    return error.message;
  if (error instanceof NotPrivate) return SHARED;
  if (error instanceof TooManyEntries) return NOTES.tooMany;
  if (!(error instanceof ProblemError)) return NOTES.lost;
  if (isSignedOut(error)) return SIGNED_OUT;
  if (isFull(error)) return fullNote(error);
  return error.status === 413 ? NOTES.tooLarge : error.title;
}

/** In the order the receipt counts them. */
export const RESULT: Readonly<Record<Outcome | Line["outcome"], string>> = {
  imported: NOTES.imported,
  known: NOTES.known,
  detailed: NOTES.detailed,
  copy: NOTES.copy,
  files: NOTES.files,
  waiting: NOTES.waiting,
  failed: NOTES.failed,
  details: NOTES.details,
  trash: NOTES.leftOut,
  other: NOTES.leftOut,
  refused: NOTES.refused,
};

export class LibraryImport {
  readonly #options: ImportOptions;
  #host: ImportHost | null = null;
  #phase: Phase = "choose";
  #reason: string | null = null;
  #again = false;
  #controller = new AbortController();
  #home: string | null = null;
  #rows: Row[] = [];
  #groups: Group[] = [];
  #albums: Album[] = [];
  #lines: readonly Line[] = [];
  #unreadable: readonly string[] = [];
  #missing: readonly string[] = [];
  /** The person's own copy of each content; for the video of a Live Photo, its photo. */
  #assets = new Map<string, string>();
  /** Content that Photos shows the person from someone else's space only. */
  #theirs = new Set<string>();
  #folders = new Map<string, Promise<Folder>>();
  /** One `Idempotency-Key` per request body, until its answer is known. */
  readonly #keys = new Map<string, string>();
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

  get phase(): Phase {
    return this.#phase;
  }

  get busy(): boolean {
    return ["reading", "checking", "running"].includes(this.#phase);
  }

  get view(): ImportView {
    this.#view ??= {
      phase: this.#phase,
      ...this.#count,
      reason: this.#reason,
      summary: ["ready", "stopped", "finished"].includes(this.#phase)
        ? this.#summary()
        : null,
      unfinished:
        this.#phase === "running" ||
        this.#rows.some(
          (row) =>
            row.outcome === "waiting" ||
            (row.outcome === "failed" && row.item.source.size > 0),
        ) ||
        this.#late().length > 0 ||
        this.#open().length > 0 ||
        this.#albums.some((album) => !album.filled),
      again: this.#again,
    };
    return this.#view;
  }

  #summary(): Summary {
    const rows = this.#rows;
    const count = (test: (row: Row) => boolean): number =>
      rows.filter(test).length;
    const fresh = this.#groups.filter((group) => !group.stored);
    const lines = (outcome: Line["outcome"]): number =>
      this.#lines.filter((l) => l.outcome === outcome).length;
    const first = (line: Line): boolean =>
      line.outcome === "refused" || line.note === UNREAD;
    const noted = (line: Line): { path: string; note: string }[] =>
      line.note && line.listed ? [{ path: line.path, note: line.note }] : [];
    const told = (row: Row): { path: string; note: string }[] => {
      const note = row.failure ?? row.note;
      return note ? [{ path: row.item.source.path, note }] : [];
    };
    return {
      photos: count((row) => row.item.kind === "photo"),
      videos: count((row) => row.item.kind === "video"),
      others: count((row) => row.item.kind === "other"),
      known: count(
        (row) => row.outcome === "known" || row.outcome === "detailed",
      ),
      detailing:
        this.#phase === "finished"
          ? 0
          : this.#open().filter((group) => group.copy).length,
      undetailed:
        this.#groups.filter(
          (group) => group.stored && group.details === "without",
        ).length + (this.#phase === "finished" ? this.#open().length : 0),
      shared: this.#groups.filter(
        (group) => !group.stored && this.#theirs.has(group.hash),
      ).length,
      copies: count((row) => row.outcome === "copy"),
      fresh: fresh.length,
      freshBytes: fresh.reduce(
        (sum, group) => sum + (group.rows[0]?.item.source.size ?? 0),
        0,
      ),
      archived: count((row) => row.item.archived),
      trash: lines("trash"),
      leftOut: lines("other"),
      entries: rows.length + this.#lines.length,
      unreadable: this.#unreadable,
      missing: this.#missing,
      refused:
        lines("refused") -
        this.#unreadable.length +
        count((row) => row.outcome === "failed"),
      orphans: this.#lines.filter((line) => line.note === NO_PICTURE).length,
      broken: this.#lines.filter((line) => line.note === UNREAD).length,
      albums: this.#albums.map((album) => ({
        title: album.plan.title,
        count: new Set(album.rows.map((row) => row.hash ?? row)).size,
        existing: album.existing,
        note: album.note,
      })),
      attention: [
        // What is missing comes first: the dialog shows only the start of a long list.
        ...this.#lines.filter(first).flatMap(noted),
        ...rows.filter((row) => row.failure).flatMap(told),
        ...rows.filter((row) => !row.failure).flatMap(told),
        ...this.#lines.filter((line) => !first(line)).flatMap(noted),
      ],
    };
  }

  /** One line per entry of the selection. */
  receipt(): readonly ReceiptLine[] {
    const missing = new Set(
      this.#groups.filter((group) => !group.stored).map((group) => group.hash),
    );
    return [
      ...this.#rows.map((row) => ({
        path: row.item.source.path,
        result:
          RESULT[
            row.outcome === "copy" && missing.has(row.hash ?? "")
              ? "waiting"
              : row.outcome
          ],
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
    this.#unreadable = [];
    this.#missing = [];
    this.#assets.clear();
    this.#theirs.clear();
    this.#folders.clear();
    this.#keys.clear();
    this.#again = false;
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
      if (!this.#home || !(await inSessionHousehold(api, household, signal)))
        throw new Halt(SWITCHED);
      const selection = await readSelection(files, signal);
      const found = await readExport(selection, signal, (done, total) => {
        this.#progress(done, total, done / total);
      });
      this.#unreadable = selection.unreadable;
      this.#missing = selection.missing;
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
      const shown = new Map<string, Row[]>(
        found.albums.map((album) => [album.folder, []]),
      );
      for (const row of this.#rows)
        if (row.item.kind !== "other") shown.get(row.item.folder)?.push(row);
      this.#albums = found.albums.map((plan) => ({
        plan,
        rows: shown.get(plan.folder) ?? [],
        existing: false,
        id: null,
        filled: false,
        note: null,
      }));
      if (this.#rows.length === 0)
        throw new Halt(
          this.#unreadable.length > 0
            ? `${this.#unreadable.join(", ")} could not be read. Download it again as a ZIP file, then choose all parts together.`
            : NOTES.nothing,
        );
      await this.#look(api, signal);
    } catch (error) {
      this.#to("choose", signal.aborted ? null : why(error));
    }
  }

  /** Looks up again what Stube has, without reading the pictures again. */
  async again(): Promise<void> {
    if (!this.#host || this.busy || !this.#again) return;
    this.#groups = [];
    this.#assets.clear();
    this.#theirs.clear();
    for (const row of this.#rows)
      Object.assign(row, {
        outcome: "waiting",
        note: row.item.note,
        failure: null,
      });
    const { signal } = (this.#controller = new AbortController());
    await this.#look(this.#host.api, signal);
  }

  async #look(api: ApiAccess, signal: AbortSignal): Promise<void> {
    this.#again = false;
    this.#to("checking");
    try {
      await this.#check(api, signal);
      this.#to("ready");
    } catch (error) {
      this.#again =
        !(error instanceof Halt || isSignedOut(error)) &&
        this.#rows.some((row) => row.hash);
      this.#to("choose", signal.aborted ? null : why(error));
    }
  }

  async #check(api: ApiAccess, signal: AbortSignal): Promise<void> {
    const total = this.#rows.reduce(
      (sum, row) => sum + row.item.source.size,
      0,
    );
    let [done, read] = [0, 0];
    await this.#each(this.#rows, async (row) => {
      if (!row.hash)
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
    await this.#findPlaces(api, signal);
    const own = new Set(
      (await this.#own(api, signal)).map((album) => album.title),
    );
    for (const album of this.#albums)
      album.existing = own.has(album.plan.title);
  }

  async #hash(row: Row, signal: AbortSignal): Promise<void> {
    if (row.item.source.size === 0) throw new Unreadable(NOTES.empty);
    const file = await this.#read(row.item, signal);
    row.hash =
      (await this.#options.hash(file, signal)) ?? (await blake3Hex(file));
  }

  async #read(item: ExportItem, signal: AbortSignal): Promise<File> {
    try {
      return new File([await item.source.open(signal)], item.name);
    } catch {
      signal.throwIfAborted();
      throw new Unreadable(NOTES.unread);
    }
  }

  /** Puts rows with the same bytes together. A name Photos can show is stored, best outside the albums. */
  #group(): void {
    const groups = new Map(this.#groups.map((group) => [group.hash, group]));
    const order = (row: Row): number =>
      Number(row.item.kind === "other") * 2 + Number(row.inAlbum);
    const rows = [...this.#rows].sort((a, b) => order(a) - order(b));
    for (const row of rows) {
      if (!row.hash) continue;
      const group = groups.get(row.hash);
      if (group?.rows.includes(row)) continue;
      if (group) {
        group.rows.push(row);
        const known = group.rows.some(
          ({ outcome }) => outcome === "known" || outcome === "detailed",
        );
        row.outcome = known ? "known" : "copy";
      } else
        groups.set(row.hash, {
          hash: row.hash,
          rows: [row],
          uploadKey: `"${crypto.randomUUID()}"`,
          location: null,
          stored: false,
          sent: 0,
          details: "open",
          copy: null,
        });
    }
    this.#groups = [...groups.values()];
    for (const { rows: same } of this.#groups) {
      // The bytes are the same picture, so its details in another folder are its own.
      if (same.some((row) => row.item.details))
        for (const row of same)
          if (!row.item.details && row.item.kind !== "other") row.note = null;
      if (same.some((row) => row.item.kind !== "other"))
        for (const row of same) if (row.item.kind === "other") row.note = null;
    }
  }

  /** Starts the import, or goes on with what is left. */
  async start(): Promise<void> {
    const host = this.#host;
    if (!host || this.busy || !this.view.unfinished || this.#rows.length === 0)
      return;
    const { api } = host;
    const { signal } = (this.#controller = new AbortController());
    for (const row of this.#rows) row.failure = null;
    // What kept the details away may be over.
    for (const group of this.#groups)
      if (group.details === "without") group.details = "open";
    // They may have been shared or changed since.
    this.#folders.clear();
    this.#to("running");
    this.#progress(0, this.#groups.filter((group) => !group.stored).length, 0);
    try {
      await this.#sameHome(api, signal);
      for (const row of this.#rows)
        if (!row.hash)
          await this.#hash(row, signal).catch((error: unknown) => {
            signal.throwIfAborted();
            row.failure = why(error);
          });
      this.#group();
      await this.#store(api, signal);
      await this.#settle(api, signal);
      await this.#addDetails(api, signal);
      for (const album of this.#albums)
        if (!album.filled) await this.#fill(api, album, signal);
      this.#to("finished");
    } catch (error) {
      this.#to(
        "stopped",
        signal.aborted ? null : why(await this.#reasonOf(api, error)),
      );
    }
    for (const cb of this.#landed) cb();
  }

  /** After a switch or a sign-out the server refuses for reasons that say nothing; those do. */
  async #reasonOf(api: ApiAccess, error: unknown): Promise<unknown> {
    if (
      isSignedOut(error) ||
      !(error instanceof ProblemError || error instanceof NotPrivate)
    )
      return error;
    return this.#sameHome(api, new AbortController().signal).then(
      () => error,
      (other: unknown) =>
        other instanceof Halt || isSignedOut(other) ? other : error,
    );
  }

  async #store(api: ApiAccess, signal: AbortSignal): Promise<void> {
    const left = this.#groups.filter((group) => !group.stored);
    const size = (group: Group): number => group.rows[0]?.item.source.size ?? 0;
    const total = left.reduce((sum, group) => sum + size(group), 0);
    let done = 0;
    const report = (): void => {
      const sent = left.reduce(
        (sum, group) => sum + (group.stored ? size(group) : group.sent),
        0,
      );
      this.#progress(done, left.length, total === 0 ? 1 : sent / total);
    };
    report();
    await this.#each(left, async (group) => {
      const [first] = group.rows;
      if (!first) return;
      try {
        await this.#storeOne(api, group, first.item, report, signal);
        group.stored = true;
        first.outcome = first.item.kind === "other" ? "files" : "imported";
      } catch (error) {
        await this.#endOn(api, error, signal);
        first.outcome = "failed";
        first.failure = why(error);
      }
      done += 1;
      report();
    });
  }

  /** Throws what another file would meet as well. */
  async #endOn(
    api: ApiAccess,
    error: unknown,
    signal: AbortSignal,
  ): Promise<void> {
    signal.throwIfAborted();
    if (
      !(error instanceof ProblemError || error instanceof Unreadable) ||
      isFull(error)
    )
      throw error;
    const reason = await this.#reasonOf(api, error);
    if (reason instanceof Halt || isSignedOut(reason)) throw reason;
  }

  /** The details of `group`, from the first of its rows that has some, best certain ones. */
  async #notes(group: Group): Promise<Notes | null> {
    for (const row of [...group.rows].sort(
      (a, b) => Number(a.item.unsure) - Number(b.item.unsure),
    )) {
      const text = row.item.details && xmpFor(row.item.details);
      if (!text) continue;
      const xmp = new Blob([text]);
      return { row, xmp, hash: await blake3Hex(xmp) };
    }
    return null;
  }

  /** What is in Stube and may still lack its details. */
  #open(): Group[] {
    return this.#groups.filter(
      (group) =>
        group.stored &&
        group.details === "open" &&
        group.rows.some(({ item }) => speaks(item.details)),
    );
  }

  #without(group: Group, notes: Notes, reason: string): void {
    group.details = "without";
    group.copy = null;
    notes.row.failure = reason;
  }

  /** Finds where the details of stored pictures go. An XMP file that is there already stays. */
  async #findPlaces(api: ApiAccess, signal: AbortSignal): Promise<void> {
    // Until Photos has a picture, nobody can say who sees it.
    const open = this.#open().filter((group) => this.#assets.has(group.hash));
    const videos = open.filter((group) =>
      group.rows.some((row) => row.item.kind === "video"),
    );
    const copies = await findCopies(
      {
        api,
        signal,
        persist: (ask) => this.#persist(ask, signal),
        each: (all, work) => this.#each(all, work),
        onAsked: (done, total) => {
          this.#progress(done, total, done / total);
        },
      },
      new Map(open.map(({ hash }) => [hash, this.#assets.get(hash) ?? ""])),
      new Set(videos.map(({ hash }) => hash)),
    );
    const told = new Set(
      open
        .filter(({ hash }) => copies.get(hash) !== "clip")
        .map((g) => this.#assets.get(g.hash)),
    );
    for (const group of open) {
      const copy = copies.get(group.hash) ?? "gone";
      const notes = await this.#notes(group);
      if (!notes) continue;
      if (typeof copy === "string") {
        // The details of a Live Photo go to its photo.
        if (copy === "clip" && told.has(this.#assets.get(group.hash)))
          group.details = "there";
        else this.#without(group, notes, NO_DETAILS[copy]);
        if (copy === "unanswered" && this.#phase === "running")
          group.details = "open";
        continue;
      }
      group.copy = copy;
      const { row } = notes;
      const taken = row.item.details?.taken ?? null;
      const differs = taken !== null && !(Math.abs(copy.taken - taken) < DAY);
      if (differs && (row.item.kind === "video" || copy.dated))
        row.note = row.item.kind === "video" ? VIDEO_DATE : OWN_DATE;
      if ((await this.#judge(group, notes, copy)) && row.item.unsure)
        this.#without(group, notes, UNSURE);
    }
  }

  /** Whether there is still room for the details beside `copy`; says so when other ones are there. */
  async #judge(
    group: Group,
    notes: Notes,
    { folder, name }: Pick<Copy, "folder" | "name">,
  ): Promise<boolean> {
    const beside = xmpBeside(folder, name);
    if (beside.length === 0) return true;
    const ours = new Set<string | null>();
    for (const { item } of group.rows) {
      const text = speaks(item.details) && xmpFor(item.details);
      if (text) ours.add(await blake3Hex(new Blob([text])));
    }
    // Photos prefers another one to ours.
    if (beside.every((hash) => ours.has(hash))) group.details = "there";
    else this.#without(group, notes, OTHER_XMP);
    return false;
  }

  /** Adds the details to pictures that were in Stube before. */
  async #addDetails(api: ApiAccess, signal: AbortSignal): Promise<void> {
    // The files may have been moved, shared or changed since the preview.
    await this.#findPlaces(api, signal);
    const open = this.#open().filter((group) => group.copy);
    let done = 0;
    await this.#each(open, async (group) => {
      const notes = await this.#notes(group);
      if (
        !notes ||
        !group.copy ||
        !(await this.#judge(group, notes, group.copy))
      )
        return;
      try {
        await this.#sameHome(api, signal);
        // It may have been shared while the others were written.
        const asset = this.#assets.get(group.hash) ?? "";
        if (await this.#persist(() => isSeen(api, asset, signal), signal))
          this.#without(group, notes, NO_DETAILS.seen);
        else {
          await this.#writeXmp(
            api,
            group.copy.folder,
            group.copy.name,
            notes,
            signal,
          );
          group.details = "there";
          if (notes.row.item.kind !== "other") notes.row.outcome = "detailed";
        }
      } catch (error) {
        await this.#endOn(api, error, signal);
        if (error instanceof ProblemError && error.type === NAME_CONFLICT) {
          // Another tab may have written the same.
          const { folder, name } = group.copy;
          const names = await this.#persist(
            () => listNames(api, folder.id, signal),
            signal,
          );
          if (
            await this.#judge(group, notes, {
              folder: { id: folder.id, names },
              name,
            })
          )
            this.#without(group, notes, OTHER_XMP);
        } else if (error instanceof ProblemError && error.status === 403)
          this.#without(group, notes, NO_DETAILS.seen);
        else {
          this.#without(group, notes, why(error));
          group.details = "open";
        }
      }
      this.#progress((done += 1), open.length, done / open.length);
    });
  }

  /** Creates the XMP file for `name`, only if there is none and only the person can see it. */
  async #writeXmp(
    api: ApiAccess,
    folder: Folder,
    name: string,
    { xmp, hash }: Notes,
    signal: AbortSignal,
  ): Promise<void> {
    const upload = {
      hash,
      uploadKey: `"${crypto.randomUUID()}"`,
      location: null,
      sent: 0,
    };
    const quiet = (): void => undefined;
    const blob = await this.#upload(
      api,
      upload,
      () => Promise.resolve(xmp),
      quiet,
      signal,
    );
    const file = {
      parent: folder.id,
      name: `${name}.xmp`,
      blob,
      media_type: "application/rdf+xml",
    };
    await this.#createFile(
      api,
      { ...file, on_conflict: "fail", private_home_only: true },
      signal,
    );
    folder.names.set(nameKey(file.name), hash);
  }

  async #storeOne(
    api: ApiAccess,
    group: Group,
    item: ExportItem,
    report: () => void,
    signal: AbortSignal,
  ): Promise<void> {
    const notes = await this.#notes(group);
    const details = notes?.row.item.details;
    const place = await this.#folder(api, item.folder, signal);
    for (let tries = 1; ; tries += 1) {
      const { name, held } = freeName(
        place,
        fileName(item.name),
        group.hash,
        notes?.hash ?? null,
      );
      // An earlier run may not have had the details; they follow once Photos has the picture.
      if (held) return;
      // Taken at once, so that a transfer beside this one looks for another.
      place.names.set(nameKey(name), group.hash);
      try {
        const blob = await this.#upload(
          api,
          group,
          () => this.#read(item, signal),
          report,
          signal,
        );
        await this.#sameHome(api, signal);
        if (notes && !place.names.has(nameKey(`${name}.xmp`)))
          await this.#writeXmp(api, place, name, notes, signal);
        await this.#createFile(
          api,
          {
            parent: place.id,
            on_conflict: "fail",
            private_home_only: true,
            name,
            blob,
            ...(item.mediaType ? { media_type: item.mediaType } : {}),
            modified_at: new Date(
              details?.taken ?? item.source.modified,
            ).toISOString(),
          },
          signal,
        );
        group.details = "there";
        return;
      } catch (error) {
        place.names.delete(nameKey(name));
        if (isSignedOut(error)) throw error;
        if (error instanceof ProblemError && error.status === 403)
          throw new NotPrivate();
        // The server no longer holds the bytes: a retry sends them again.
        if (error instanceof ProblemError && error.status === 404) {
          group.location = null;
          group.uploadKey = `"${crypto.randomUUID()}"`;
        }
        if (
          tries >= NAME_TRIES ||
          !(error instanceof ProblemError && error.type === NAME_CONFLICT)
        )
          throw error;
        for (const [key, hash] of await listNames(api, place.id, signal))
          place.names.set(key, hash);
      }
    }
  }

  /** Sends the bytes and answers their hash as the server computed it. */
  async #upload(
    api: ApiAccess,
    to: Pick<Group, "hash" | "uploadKey" | "location" | "sent">,
    open: () => Promise<Blob>,
    report: () => void,
    signal: AbortSignal,
  ): Promise<string> {
    const file = await open();
    const renew = (): void => {
      to.location = null;
      to.sent = 0;
      to.uploadKey = `"${crypto.randomUUID()}"`;
    };
    let offset = 0;
    if (to.location)
      offset = await uploadOffset(api, to.location, signal).catch(() => {
        renew();
        return 0;
      });
    if (!to.location) {
      const started = await this.#persist(
        () => startUpload(api, file.size, to.hash, signal, to.uploadKey),
        signal,
      ).catch((error: unknown) => {
        if (!retriesWithSameKey(error)) renew();
        throw error;
      });
      if (started.completion) return started.completion.blake3;
      to.location = started.location;
    }
    const blob = await appendAll(api, {
      file,
      location: to.location,
      offset,
      chunkSize: CHUNK,
      retries: 8,
      retryDelay: (attempt) => Math.min(30_000, 1000 * 2 ** attempt),
      signal,
      onOffset: (at) => {
        to.sent = at;
        report();
      },
      onGone: renew,
    });
    if (blob !== to.hash) {
      renew();
      throw new Unreadable(NOTES.changedWhileRead);
    }
    return blob;
  }

  #folder(
    api: ApiAccess,
    exported: string,
    signal: AbortSignal,
  ): Promise<Folder> {
    const leaf = exported.slice(exported.lastIndexOf("/") + 1);
    const name = leaf === "" ? "" : fileName(leaf);
    const at = nameKey(name);
    let found = this.#folders.get(at);
    if (!found) {
      const make = (parent: string, called: string): Promise<Folder> =>
        privateFolder(
          api,
          parent,
          called,
          (folder, s) => this.#createFolder(api, folder, s),
          signal,
        );
      found =
        name === ""
          ? this.#sameHome(api, signal).then(() =>
              make(this.#home ?? "", importFolder),
            )
          : this.#folder(api, "", signal).then((top) => make(top.id, name));
      this.#folders.set(at, found);
      found.catch(() => this.#folders.delete(at));
    }
    return found;
  }

  #createFile(
    api: ApiAccess,
    file: Schemas["FilesNewFile"],
    signal: AbortSignal,
  ): Promise<Schemas["FilesNode"]> {
    const ask = async (key: string): Promise<Schemas["FilesNode"]> =>
      (
        await clientOf(api).POST("/api/files/v1/files", {
          params: { header: idempotent(key) },
          body: file,
          signal,
        })
      ).data;
    return this.#once(`file ${JSON.stringify(file)}`, ask, signal);
  }

  #createFolder(
    api: ApiAccess,
    folder: Schemas["FilesNewFolder"],
    signal: AbortSignal,
  ): Promise<Schemas["FilesNode"]> {
    const ask = async (key: string): Promise<Schemas["FilesNode"]> =>
      (
        await clientOf(api).POST("/api/files/v1/folders", {
          params: { header: idempotent(key) },
          body: folder,
          signal,
        })
      ).data;
    return this.#once(`folder ${JSON.stringify(folder)}`, ask, signal);
  }

  /** Creates something once: a lost answer is asked for again under the same key. */
  async #once<T>(
    request: string,
    ask: (key: string) => Promise<T>,
    signal: AbortSignal,
  ): Promise<T> {
    const key = this.#keyFor(request);
    try {
      const made = await this.#persist(() => ask(key), signal);
      this.#keys.delete(request);
      return made;
    } catch (error) {
      if (!retriesWithSameKey(error)) this.#keys.delete(request);
      throw error;
    }
  }

  #keyFor(request: string): string {
    const key = this.#keys.get(request) ?? crypto.randomUUID();
    this.#keys.set(request, key);
    return key;
  }

  /** Tries again after a break, a busy server or a rate limit. */
  async #persist<T>(ask: () => Promise<T>, signal: AbortSignal): Promise<T> {
    for (let attempt = 1; ; attempt += 1) {
      signal.throwIfAborted();
      try {
        return await ask();
      } catch (error) {
        signal.throwIfAborted();
        if (
          attempt >= TRIES ||
          !(transient(error) || retriesWithSameKey(error)) ||
          isFull(error)
        )
          throw error;
        await (this.#options.pause ?? sleep)(
          Math.min(30_000, 500 * 2 ** attempt),
          signal,
        );
      }
    }
  }

  async #lookUp(
    api: ApiAccess,
    hashes: readonly string[],
    signal: AbortSignal,
  ): Promise<void> {
    for (let at = 0; at < hashes.length; at += LOOKUP_MAX) {
      const { data } = await this.#persist(
        () =>
          clientOf(api).POST("/api/photos/v1/assets/lookup", {
            body: { blake3: hashes.slice(at, at + LOOKUP_MAX) },
            signal,
          }),
        signal,
      );
      const { found, own } = data;
      for (const hash of Object.keys(found)) this.#theirs.add(hash);
      for (const [hash, asset] of Object.entries(own)) {
        this.#assets.set(hash, asset);
        this.#theirs.delete(hash);
      }
    }
  }

  /** What is stored and not in Photos yet, by hash. */
  #late(): string[] {
    return this.#groups
      .filter(
        (group) =>
          group.stored && group.rows.some((row) => row.item.kind !== "other"),
      )
      .map((group) => group.hash)
      .filter((hash) => !this.#assets.has(hash));
  }

  /** Waits until Photos has made its assets, for as long as new ones keep coming. */
  async #settle(api: ApiAccess, signal: AbortSignal): Promise<void> {
    const now = this.#options.now ?? (() => Date.now());
    const total = this.#late().length;
    this.#progress(0, 0, null);
    let since = now();
    for (let wait = 1000, before = total; before > 0;) {
      await this.#lookUp(api, this.#late(), signal);
      const left = this.#late().length;
      if (left < before) [since, wait] = [now(), 1000];
      before = left;
      if (left === 0 || now() - since >= QUIET) break;
      await (this.#options.pause ?? sleep)(wait, signal);
      wait = Math.min(wait * 2, 15_000);
    }
    const late = new Set(this.#late());
    for (const row of this.#rows)
      if (row.hash && late.has(row.hash)) row.failure = LATE;
    if (late.size < total) for (const cb of this.#landed) cb();
  }

  /** The person's albums that nobody else can open, as far as the list says. */
  async #own(
    api: ApiAccess,
    signal: AbortSignal,
  ): Promise<{ id: string; title: string }[]> {
    const own = await this.#persist(
      () => listEvery(api, signal, "owned", LIST_PAGE),
      signal,
    );
    return own
      .filter((album) => !album.shared)
      .map(({ id, title }) => ({ id, title: title.normalize() }));
  }

  async #fill(
    api: ApiAccess,
    album: Album,
    signal: AbortSignal,
  ): Promise<void> {
    const { rows } = album;
    const assets = (): string[] =>
      rows.flatMap((row) =>
        row.hash ? (this.#assets.get(row.hash) ?? []) : [],
      );
    album.note = null;
    if (assets().length > 0) {
      await this.#sameHome(api, signal);
      const { title } = album.plan;
      album.id = null;
      for (const own of await this.#own(api, signal))
        // The list does not know about links.
        if (own.title === title && !(await granted(api, own.id, signal))) {
          album.id = own.id;
          break;
        }
      const once = async <T>(
        request: string,
        ask: (key: string) => Promise<T>,
      ): Promise<T> => {
        const key = this.#keyFor(request);
        try {
          const answer = await this.#persist(() => ask(key), signal);
          this.#keys.delete(request);
          return answer;
        } catch (error) {
          if (!retriesWithSameKey(error)) this.#keys.delete(request);
          throw error;
        }
      };
      album.id ??= (
        await once(`album ${title}`, (key) =>
          createAlbum(api, { title, description: "" }, key, signal),
        )
      ).id;
      const { id } = album;
      const add = async (): Promise<number> => {
        const unique = [...new Set(assets())].sort();
        let refused = 0;
        for (let at = 0; at < unique.length; at += ADD_LIMIT) {
          const part = unique.slice(at, at + ADD_LIMIT);
          const { skipped } = await once(`add ${id} ${part.join()}`, (key) =>
            addToAlbum(api, id, part, key, signal),
          );
          refused += skipped.filter(
            (skip) => skip.reason !== "already-present",
          ).length;
        }
        return refused;
      };
      let refused = await add();
      if (refused > 0) {
        // A video has become part of a Live Photo since the lookup: its photo stands for it now.
        const hashes = [...new Set(rows.flatMap((row) => row.hash ?? []))];
        for (const hash of hashes) this.#assets.delete(hash);
        await this.#lookUp(api, hashes, signal);
        refused = assets().length > 0 ? await add() : 0;
      }
      if (refused > 0) album.note = `${String(refused)} could not be added`;
    }
    const absent = rows.filter(
      (row) => !row.hash || !this.#assets.has(row.hash),
    ).length;
    if (absent > 0)
      album.note = `${String(absent)} of its items are not in Photos yet`;
    album.filled = album.note === null;
  }

  /** Refuses to go on in another household or account than the one the export was chosen in. */
  async #sameHome(api: ApiAccess, signal: AbortSignal): Promise<void> {
    if (
      (await this.#persist(() => homeRoot(api, signal), signal)) !== this.#home
    )
      throw new Halt(SWITCHED);
  }

  /** Runs `work` for all, a few at a time. The first error ends it once those running are over. */
  async #each<T>(
    all: readonly T[],
    work: (one: T) => Promise<void>,
  ): Promise<void> {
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
            label: NOTES.progress,
            done: this.#count.done,
            total: this.#count.total,
          }
        : null,
    );
    for (const cb of this.#listeners) cb();
  }
}

/**
 * The name for a file of these bytes: its own, or one with a piece of the hash when other bytes have
 * it. `held` says that the folder has them under it already.
 */
function freeName(
  folder: Folder,
  name: string,
  hash: string,
  xmp: string | null,
): { readonly name: string; readonly held: boolean } {
  const dot = name.lastIndexOf(".");
  const [stem, extension] =
    dot > 0 ? [name.slice(0, dot), name.slice(dot)] : [name, ""];
  const names = [
    name,
    `${stem} (${hash.slice(0, 8)})${extension}`,
    `${stem} (${hash.slice(0, 16)})${extension}`,
  ];
  for (const tried of names) {
    if (folder.names.get(nameKey(tried)) === hash)
      return { name: tried, held: true };
    const beside = folder.names.get(nameKey(`${tried}.xmp`));
    // Details left by another picture of this name are not this one's.
    if (
      !folder.names.has(nameKey(tried)) &&
      (beside === undefined || beside === xmp)
    )
      return { name: tried, held: false };
  }
  return { name: names[2] ?? name, held: false };
}
