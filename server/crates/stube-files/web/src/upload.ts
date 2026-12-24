/**
 * The upload queue (files design D21): uploads through blob storage's resumable uploads
 * (spec `resumable-uploads`), then creates the file. It lives in module scope, so it keeps running
 * when every Files window is closed, and reports through `ctx.progress`, never a background
 * surface.
 */
import {
  type ApiAccess,
  type ProgressState,
  type UploadClaim,
  ProblemError,
} from "@stube/sdk";
import {
  appendUpload,
  createFile,
  createUpload,
  deleteUpload,
  ensureFolder,
  newKey,
  uploadOffset,
} from "./api.ts";
import { hashInWorker } from "./hash.ts";

export interface UploadRequest {
  readonly file: File;
  /** The folder the upload goes to. */
  readonly parent: string;
  /** Folders below `parent` to create first, outermost first, for a dropped folder tree. */
  readonly path?: readonly string[];
}

/** Whether the claim has ended; an end that cannot be read counts as ended. */
export const claimEnded = (claim: UploadClaim, now: number): boolean =>
  !(Date.parse(claim.claimExpiresAt) > now);

export interface ClaimRequest {
  readonly claim: UploadClaim;
  readonly parent: string;
}

export type UploadState =
  "queued" | "uploading" | "done" | "failed" | "cancelled";

export interface UploadItem {
  readonly id: string;
  readonly name: string;
  readonly size: number;
  /** Bytes the server holds. */
  readonly sent: number;
  readonly state: UploadState;
  /** The problem's title when `failed`. */
  readonly error: string | null;
  /** False once a retry cannot help: the claim of a shared file ended. */
  readonly retryable: boolean;
}

/** Where the queue sends requests and reports progress: the last Files window that opened. */
export interface UploadHost {
  readonly api: ApiAccess;
  progress(taskId: string, state: ProgressState | null): void;
}

export interface UploadOptions {
  /** Uploads at a time. */
  readonly parallel?: number;
  /** Bytes per append. */
  readonly chunkSize?: number;
  /** The content's BLAKE3 as 64 hex digits, sent as `Stube-Blake3`; null sends none. */
  readonly hash?: (file: File, signal: AbortSignal) => Promise<string | null>;
  /** Milliseconds to wait before the nth retry of a broken append. */
  readonly retryDelay?: (attempt: number) => number;
  /** Broken or mismatched appends in a row before an upload fails. */
  readonly retries?: number;
  /** The clock a claim's end is read against, in milliseconds. */
  readonly now?: () => number;
}

type UploadCompletion = (parent: string, renamedTo?: string) => boolean;

interface Item {
  /** The window that picked the files can differ from the current upload host. */
  readonly source: symbol | undefined;
  readonly id: string;
  readonly request: UploadRequest | ClaimRequest;
  sent: number;
  state: UploadState;
  error: string | null;
  location: string | null;
  blake3: string | null;
  /**
   * The `Idempotency-Key` of the create, kept across retries so a create whose answer was lost is
   * not repeated, and renewed once the server answered it definitively (it stores those).
   */
  key: string;
  controller: AbortController | null;
  /** Whether the tray's batch counts it. */
  counted: boolean;
  /** Failed on a full quota; resuming the queue retries it. */
  full: boolean;
  /** Failed for good: only sharing the file again helps. */
  final: boolean;
}

const TASK = "files-upload";
const INSUFFICIENT_STORAGE = "urn:stube:problem:insufficient-storage";
const MISMATCHING_OFFSET =
  "https://iana.org/assignments/http-problem-types#mismatching-upload-offset";

/** A broken connection or a server error that a later request may not meet. */
const transient = (error: unknown): boolean =>
  !(error instanceof ProblemError) ||
  error.status === 408 ||
  error.status === 429 ||
  (error.status >= 500 && error.type !== INSUFFICIENT_STORAGE);

const plural = (n: number, one: string): string =>
  `${String(n)} ${one}${n === 1 ? "" : "s"}`;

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

const claimed = (request: Item["request"]): request is ClaimRequest =>
  "claim" in request;
const nameOf = (request: Item["request"]): string =>
  claimed(request) ? request.claim.name : request.file.name;
const sizeOf = (request: Item["request"]): number =>
  claimed(request) ? request.claim.size : request.file.size;

/** A claim past its end, or one whose end cannot be read: nothing is sent for it. */
class Unavailable extends Error {}
const EXPIRED = "The shared file expired. Share it to Files again.";
const GONE = "The shared file is no longer available. Share it to Files again.";

const snapshot = (item: Item): UploadItem => ({
  id: item.id,
  name: nameOf(item.request),
  size: sizeOf(item.request),
  sent: item.sent,
  state: item.state,
  error: item.error,
  retryable: !item.final,
});

export class UploadQueue {
  readonly #parallel: number;
  readonly #chunkSize: number;
  readonly #hash: NonNullable<UploadOptions["hash"]>;
  readonly #retryDelay: NonNullable<UploadOptions["retryDelay"]>;
  readonly #retries: number;
  readonly #now: () => number;
  #host: UploadHost | null = null;
  /** Items the window lists; finished ones leave when the queue empties. */
  readonly #items = new Map<string, Item>();
  #queued: Item[] = [];
  #running = 0;
  /** The tray's label while paused; null while running. */
  #paused: string | null = null;
  /** The batch the tray shows: every item counted since the queue last emptied. */
  #batch = { count: 0, sent: 0, total: 0 };
  #next = 0;
  /** Folders created for the current batch, by `<parent>/<name>`. */
  #folders = new Map<string, Promise<string>>();
  #view: readonly UploadItem[] | null = null;
  readonly #windows = new Map<symbol, UploadCompletion>();
  readonly #listeners = new Set<() => void>();
  #idle: (() => void)[] = [];

  constructor(options: UploadOptions = {}) {
    this.#parallel = options.parallel ?? 3;
    this.#chunkSize = options.chunkSize ?? 8 * 1024 * 1024;
    this.#hash = options.hash ?? (() => Promise.resolve(null));
    this.#retryDelay =
      options.retryDelay ??
      ((attempt) => Math.min(30_000, 1000 * 2 ** attempt));
    this.#retries = options.retries ?? 8;
    this.#now = options.now ?? (() => Date.now());
  }

  /** Sends later requests through `host`; the queue keeps it after its window closes. */
  attach(host: UploadHost): void {
    this.#host = host;
  }

  get items(): readonly UploadItem[] {
    this.#view ??= [...this.#items.values()].map(snapshot);
    return this.#view;
  }

  /** True while a quota problem or the person holds the queue. */
  get paused(): boolean {
    return this.#paused !== null;
  }

  subscribe(cb: () => void): () => void {
    this.#listeners.add(cb);
    return () => this.#listeners.delete(cb);
  }

  /** A closed window leaves its pending uploads to another open Files window. */
  onCompleted(source: symbol, notify: UploadCompletion): () => void {
    this.#windows.set(source, notify);
    return () => this.#windows.delete(source);
  }

  /** Queues `requests`; answers the id of each item, in order. */
  add(
    requests: readonly (UploadRequest | ClaimRequest)[],
    source?: symbol,
  ): string[] {
    const ids: string[] = [];
    for (const request of requests) {
      this.#next += 1;
      const item: Item = {
        id: `upload-${String(this.#next)}`,
        request,
        source,
        sent: 0,
        state: "queued",
        error: null,
        location: null,
        blake3: null,
        key: newKey(),
        controller: null,
        counted: false,
        full: false,
        final: false,
      };
      this.#items.set(item.id, item);
      ids.push(item.id);
      this.#enqueue(item);
    }
    this.#pump();
    return ids;
  }

  /**
   * Creates folders below `parent` that no upload needs, such as a dropped tree's empty ones;
   * answers the paths that could not be created.
   */
  async createFolders(
    parent: string,
    paths: readonly (readonly string[])[],
  ): Promise<string[]> {
    const api = this.#api();
    const results = await Promise.allSettled(
      paths.map((path) => this.#folder(api, parent, path)),
    );
    return paths.flatMap((path, i) => {
      const result = results[i];
      if (result?.status !== "rejected") return [];
      console.error(result.reason);
      return [path.join("/")];
    });
  }

  pause(): void {
    this.#pause("Uploads paused");
  }

  resume(): void {
    this.#paused = null;
    const full = [...this.#items.values()].filter(
      (item) => item.state === "failed" && item.full,
    );
    for (const item of full.reverse()) this.#enqueue(item, true);
    this.#pump();
  }

  /** Queues a failed upload again, from the offset the server holds, and resumes the queue. */
  retry(id: string): void {
    const item = this.#items.get(id);
    if (item?.state !== "failed" || item.final) return;
    this.#enqueue(item, true);
    this.resume();
  }

  cancel(id: string): void {
    const item = this.#items.get(id);
    if (!item || item.state === "done" || item.state === "cancelled") return;
    const running = item.state === "uploading";
    item.state = "cancelled";
    this.#uncount(item);
    this.#queued = this.#queued.filter((i) => i !== item);
    if (running) item.controller?.abort();
    else this.#discard(item);
    this.#pump();
  }

  /** Settles once nothing runs and nothing more will start. */
  idle(): Promise<void> {
    if (this.#settled()) return Promise.resolve();
    return new Promise((resolve) => this.#idle.push(resolve));
  }

  /** Queues an item, a retried one first. */
  #enqueue(item: Item, first = false): void {
    item.state = "queued";
    item.error = null;
    item.full = false;
    item.final = false;
    if (first) this.#queued.unshift(item);
    else this.#queued.push(item);
    // A claim sends no bytes, so the tray has no upload to show for it.
    if (item.counted || claimed(item.request)) return;
    item.counted = true;
    this.#batch.count += 1;
    this.#batch.sent += item.sent;
    this.#batch.total += item.request.file.size;
  }

  #uncount(item: Item): void {
    if (!item.counted) return;
    item.counted = false;
    this.#batch.count -= 1;
    this.#batch.sent -= item.sent;
    this.#batch.total -= sizeOf(item.request);
  }

  #settled(): boolean {
    return (
      this.#running === 0 &&
      (this.#paused !== null || this.#queued.length === 0)
    );
  }

  #pause(label: string): void {
    this.#paused ??= label;
    this.#changed();
  }

  #pump(): void {
    while (this.#paused === null && this.#running < this.#parallel) {
      const item = this.#queued.shift();
      if (!item) break;
      this.#running += 1;
      item.state = "uploading";
      void this.#run(item).finally(() => {
        this.#running -= 1;
        this.#pump();
      });
    }
    if (this.#settled()) {
      if (this.#paused === null) this.#endBatch();
      for (const resolve of this.#idle.splice(0)) resolve();
    }
    this.#changed();
  }

  /** The queue emptied: the tray entry ends and finished uploads leave the list. */
  #endBatch(): void {
    if (this.#batch.count > 0) this.#host?.progress(TASK, null);
    this.#batch = { count: 0, sent: 0, total: 0 };
    this.#folders = new Map();
    for (const [id, item] of this.#items) {
      item.counted = false;
      if (item.state === "done" || item.state === "cancelled")
        this.#items.delete(id);
    }
  }

  #changed(): void {
    this.#view = null;
    if (this.#batch.count > 0)
      this.#host?.progress(TASK, {
        label: this.#paused ?? `Uploading ${plural(this.#batch.count, "file")}`,
        done: this.#batch.sent,
        total: this.#batch.total,
      });
    for (const cb of this.#listeners) cb();
  }

  #sent(item: Item, offset: number): void {
    if (item.counted) this.#batch.sent += offset - item.sent;
    item.sent = offset;
  }

  async #run(item: Item): Promise<void> {
    const controller = new AbortController();
    item.controller = controller;
    const { signal } = controller;
    try {
      const api = this.#api();
      const { request } = item;
      if (claimed(request)) {
        await this.#createClaimed(api, item, request, signal);
        return;
      }
      const { file } = request;
      // Hashing reads the whole file; it needs no folder, so the two overlap.
      const [parent, blake3] = await Promise.all([
        this.#folder(api, request.parent, request.path ?? []),
        item.blake3 ?? this.#hash(file, signal),
      ]);
      item.blake3 = blake3;
      item.location ??= await createUpload(api, file.size, item.blake3, signal);
      const blob = await this.#append(api, item, file, item.location, signal);
      signal.throwIfAborted();
      const saved = await createFile(
        api,
        {
          parent,
          name: file.name,
          blob,
          ...(file.type ? { media_type: file.type } : {}),
          on_conflict: "rename",
          modified_at: new Date(file.lastModified).toISOString(),
        },
        signal,
        item.key,
      );
      this.#done(item, parent, saved);
    } catch (error) {
      if (item.state === "cancelled") {
        this.#discard(item);
        return;
      }
      const problem = error instanceof ProblemError ? error : null;
      if (!transient(error)) item.key = newKey();
      item.state = "failed";
      item.error = problem?.title ?? "The upload failed.";
      if (error instanceof Unavailable) {
        item.error = error.message;
        item.final = true;
      }
      item.full = problem?.type === INSUFFICIENT_STORAGE;
      if (item.full) this.#pause(`Uploads paused: ${item.error}`);
    } finally {
      item.controller = null;
      // Nothing of this run outlives it, such as a hash still reading after a folder failed.
      controller.abort();
    }
  }

  /** A cancel that came too late to stop the creation stays a cancel. */
  #done(item: Item, parent: string, saved?: string): void {
    if (item.state !== "uploading") return;
    item.state = "done";
    const renamedTo = saved === nameOf(item.request) ? undefined : saved;
    if (item.source && this.#windows.get(item.source)?.(parent, renamedTo)) return;
    for (const [source, notify] of this.#windows) {
      if (source !== item.source && notify(parent, renamedTo)) break;
    }
  }

  /**
   * Creates the file of a claim from its blob. The server decides: an unknown or ended claim is a
   * 404 it cannot tell from a hidden folder, and neither gets better by trying again.
   */
  async #createClaimed(
    api: ApiAccess,
    item: Item,
    { claim, parent }: ClaimRequest,
    signal: AbortSignal,
  ): Promise<void> {
    if (claimEnded(claim, this.#now())) throw new Unavailable(EXPIRED);
    try {
      await createFile(
        api,
        {
          parent,
          name: claim.name,
          blob: claim.blake3,
          ...(claim.type ? { media_type: claim.type } : {}),
          on_conflict: "rename",
        },
        signal,
        item.key,
      );
    } catch (error) {
      if (error instanceof ProblemError && error.status === 404)
        throw new Unavailable(GONE);
      throw error;
    }
    this.#done(item, parent);
  }

  #api(): ApiAccess {
    if (!this.#host)
      throw new Error("the upload queue has no window to send through");
    return this.#host.api;
  }

  /**
   * Creates the request's folders once per batch, reusing existing ones. The creation is shared
   * by siblings, so it runs without any one upload's signal.
   */
  async #folder(
    api: ApiAccess,
    root: string,
    path: readonly string[],
  ): Promise<string> {
    let parent = root;
    for (const name of path) {
      const key = `${parent}/${name}`;
      let id = this.#folders.get(key);
      if (!id) {
        id = ensureFolder(api, parent, name, new AbortController().signal);
        this.#folders.set(key, id);
        id.catch(() => this.#folders.delete(key));
      }
      parent = await id;
    }
    return parent;
  }

  /** Appends from the server's offset to the end; answers the blob's BLAKE3. */
  async #append(
    api: ApiAccess,
    item: Item,
    file: File,
    location: string,
    signal: AbortSignal,
  ): Promise<string> {
    let setbacks = 0;
    for (;;) {
      signal.throwIfAborted();
      const end = Math.min(item.sent + this.#chunkSize, file.size);
      try {
        const result = await appendUpload(
          api,
          location,
          item.sent,
          file.slice(item.sent, end),
          end === file.size,
          signal,
        );
        setbacks = 0;
        if ("blake3" in result) {
          this.#sent(item, file.size);
          this.#changed();
          return result.blake3;
        }
        this.#sent(item, result.offset);
      } catch (error) {
        setbacks += 1;
        if (signal.aborted || setbacks > this.#retries) throw error;
        try {
          await this.#recover(api, item, file, location, error, setbacks, signal);
        } catch (fatal) {
          // The upload expired or was dropped: a retry starts a new one.
          if (fatal instanceof ProblemError && fatal.status === 404) {
            item.location = null;
            this.#sent(item, 0);
          }
          throw fatal;
        }
      }
      this.#changed();
    }
  }

  /**
   * Moves `item` to the offset to go on from after a failed append: the one a mismatch names,
   * or, after a break or a transient server error, the server's. Any other problem is final.
   */
  async #recover(
    api: ApiAccess,
    item: Item,
    file: File,
    location: string,
    error: unknown,
    attempt: number,
    signal: AbortSignal,
  ): Promise<void> {
    if (error instanceof ProblemError && error.type === MISMATCHING_OFFSET) {
      const expected = error.extensions["expected-offset"];
      if (
        typeof expected === "number" &&
        Number.isSafeInteger(expected) &&
        expected >= 0 &&
        expected <= file.size
      ) {
        this.#sent(item, expected);
        return;
      }
    } else if (!transient(error)) throw error;
    await sleep(this.#retryDelay(attempt), signal);
    try {
      this.#sent(item, await uploadOffset(api, location, signal));
    } catch (failed) {
      // Still down: the next append tries again from where it was.
      if (signal.aborted || !transient(failed)) throw failed;
    }
  }

  /** Releases a cancelled upload's staged bytes; a failure only leaves them to expire. */
  #discard(item: Item): void {
    const { location } = item;
    if (!location || !this.#host) return;
    item.location = null;
    deleteUpload(this.#host.api, location).catch((error: unknown) => {
      console.error(error);
    });
  }
}

/** The page's one queue: the shell imports a bundle once per page, so it outlives every window. */
export const uploads = new UploadQueue({ hash: hashInWorker });
