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
import { appendAll, INSUFFICIENT_STORAGE, transient } from "@stube/upload";
import {
  addFile,
  createFile,
  createFolder,
  createUpload,
  deleteUpload,
  existingFolder,
  newKey,
  type FileNode,
} from "./api.ts";
import { hashInWorker } from "./hash.ts";
import { type UploadTexts, upload } from "./texts/upload-en.ts";

export interface UploadRequest {
  readonly file: File;
  /** The folder the upload goes to. */
  readonly parent: string;
  /** Folders below `parent` to create first, outermost first, for a dropped folder tree. */
  readonly path?: readonly string[];
  /** Whoever asked for it says where it went, so no Files window does. */
  readonly quiet?: true;
  /** What the window that asked for it says; unset in English. */
  readonly texts?: UploadTexts;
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
  /** False once a retry cannot help: a refused name, or an ended claim of a shared file. */
  readonly retryable: boolean;
}

/** Where the queue sends requests and reports progress: the last Files window that opened. */
export interface UploadHost {
  readonly api: ApiAccess;
  progress(taskId: string, state: ProgressState | null): void;
  /** Says how an upload of a folder ended that had files already. */
  uploaded?(message: string): void;
  /** What the window says; unset in English. */
  readonly texts?: UploadTexts;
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
  /** Failed for good: a retry would fail the same way. */
  final: boolean;
  /** Called once the file exists; a finished item leaves the list before listeners see it. */
  completed: ((created: FileNode) => void) | undefined;
}

const TASK = "files-upload";

/** An upload says why it failed in the language of the window that added it. */
const textsOf = ({ request }: Item): UploadTexts =>
  (claimed(request) ? undefined : request.texts) ?? upload;

const claimed = (request: Item["request"]): request is ClaimRequest =>
  "claim" in request;
const nameOf = (request: Item["request"]): string =>
  claimed(request) ? request.claim.name : request.file.name;
/** An upload of a folder, which may be a second try: what is there already is not added again. */
const ofFolder = (request: UploadRequest): boolean =>
  !request.quiet && (request.path?.length ?? 0) > 0;
const sizeOf = (request: Item["request"]): number =>
  claimed(request) ? request.claim.size : request.file.size;

/** A failure no retry can change; its message tells the person what to do instead. */
class Final extends Error {}

/**
 * The error to report for creating `name`: the server's own reason when it refuses the name.
 * The name is quoted because a space at either end is otherwise invisible.
 */
function refusal(
  error: unknown,
  told: UploadTexts["name"],
  name: string,
): unknown {
  const field =
    error instanceof ProblemError
      ? error.errors.find((e) => e.pointer === "/name")
      : undefined;
  return field ? new Final(told(name, field.detail)) : error;
}
const TOO_LARGE = "urn:stube:problem:payload-too-large";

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
  /** Those of them that were not there before, so nothing in them can be. */
  readonly #fresh = new Set<string>();
  /** How many files of the batch were new, and how many its folders had already. */
  #outcome = { added: 0, there: 0 };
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

  get #texts(): UploadTexts {
    return this.#host?.texts ?? upload;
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

  /** Queues `requests`; answers the id of each item, in order. `completed` follows each one. */
  add(
    requests: readonly (UploadRequest | ClaimRequest)[],
    source?: symbol,
    completed?: (created: FileNode) => void,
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
        completed,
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
      paths.map((path) => this.#folder(api, parent, path, this.#texts)),
    );
    return paths.flatMap((path, i) => {
      const result = results[i];
      if (result?.status !== "rejected") return [];
      console.error(result.reason);
      return [path.join("/")];
    });
  }

  pause(): void {
    this.#pause(this.#texts.paused);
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

  /** Takes what is over off the list; failed uploads go too, with their Retry. */
  clear(): void {
    for (const [id, item] of this.#items) {
      if (item.state === "queued" || item.state === "uploading") continue;
      if (item.state === "failed") this.#discard(item);
      this.#uncount(item);
      this.#items.delete(id);
    }
    // A pause left by a full quota would hold the next upload.
    if (this.#queued.length === 0) this.#paused = null;
    // The tray entry ends here: an emptied batch no longer reports itself.
    if (this.#batch.count === 0) this.#host?.progress(TASK, null);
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
    const { added, there } = this.#outcome;
    if (there > 0) this.#host?.uploaded?.(this.#texts.outcome(added, there));
    this.#outcome = { added: 0, there: 0 };
    this.#batch = { count: 0, sent: 0, total: 0 };
    this.#folders = new Map();
    this.#fresh.clear();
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
        label: this.#paused ?? this.#texts.uploading(this.#batch.count),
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
      const texts = textsOf(item);
      // Hashing reads the whole file; it needs no folder, so the two overlap.
      const [parent, blake3] = await Promise.all([
        this.#folder(api, request.parent, request.path ?? [], texts),
        item.blake3 ?? this.#hash(file, signal),
      ]);
      item.blake3 = blake3;
      const body = {
        parent,
        name: file.name,
        ...(file.type ? { media_type: file.type } : {}),
        on_conflict: "rename" as const,
        ...(ofFolder(request) ? { skip_same: true } : {}),
        modified_at: new Date(file.lastModified).toISOString(),
      };
      if (
        blake3 &&
        ofFolder(request) &&
        !item.location &&
        !this.#fresh.has(parent)
      ) {
        const known = await this.#known(
          api,
          { ...body, blob: blake3 },
          texts,
          signal,
        );
        if (known) {
          this.#sent(item, file.size);
          this.#done(item, parent, known);
          return;
        }
      }
      item.location ??= await createUpload(api, file.size, item.blake3, signal);
      const blob = await this.#append(api, item, file, item.location, signal);
      signal.throwIfAborted();
      const saved = await addFile(
        api,
        { ...body, blob },
        signal,
        item.key,
      ).catch((error: unknown) => {
        throw refusal(error, texts.name, file.name);
      });
      this.#done(item, parent, saved);
    } catch (error) {
      if (item.state === "cancelled") {
        this.#discard(item);
        return;
      }
      const problem = error instanceof ProblemError ? error : null;
      if (!transient(error)) item.key = newKey();
      item.state = "failed";
      const t = textsOf(item);
      item.error = problem ? t.other(problem.title) : t.failed;
      if (error instanceof Final) {
        item.error = error.message;
        item.final = true;
      }
      if (problem?.type === TOO_LARGE) {
        item.error = t.tooLarge;
        item.final = true;
      }
      item.full = problem?.type === INSUFFICIENT_STORAGE;
      if (problem && item.full) item.error = t.noSpace(problem);
      if (item.full) this.#pause(this.#texts.pausedFor(item.error));
    } finally {
      item.controller = null;
      // Nothing of this run outlives it, such as a hash still reading after a folder failed.
      controller.abort();
    }
  }

  /**
   * The file when the folder has it, or when the server still holds its bytes of an upload that
   * broke off. Undefined when its bytes are needed: the server says no more than that.
   */
  async #known(
    api: ApiAccess,
    body: Parameters<typeof addFile>[1],
    texts: UploadTexts,
    signal: AbortSignal,
  ): Promise<Awaited<ReturnType<typeof addFile>> | undefined> {
    try {
      return await addFile(api, body, signal);
    } catch (error) {
      if (error instanceof ProblemError && error.status === 404)
        return undefined;
      throw refusal(error, texts.name, body.name);
    }
  }

  /** A cancel that came too late to stop the creation stays a cancel. */
  #done(
    item: Item,
    parent: string,
    answer?: Awaited<ReturnType<typeof addFile>>,
  ): void {
    if (item.state !== "uploading") return;
    item.state = "done";
    this.#outcome[answer?.there ? "there" : "added"] += 1;
    const saved = answer?.file;
    if (saved) item.completed?.(saved);
    if (!claimed(item.request) && item.request.quiet) return;
    const renamedTo =
      answer?.there || saved?.name === nameOf(item.request)
        ? undefined
        : saved?.name;
    if (item.source && this.#windows.get(item.source)?.(parent, renamedTo))
      return;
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
    if (claimEnded(claim, this.#now())) throw new Final(textsOf(item).expired);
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
        throw new Final(textsOf(item).gone);
      throw refusal(error, textsOf(item).name, claim.name);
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
    texts: UploadTexts,
  ): Promise<string> {
    let parent = root;
    for (const name of path) {
      const key = `${parent}/${name}`;
      let id = this.#folders.get(key);
      if (!id) {
        id = createFolder(api, parent, name, new AbortController().signal).then(
          (made) => {
            this.#fresh.add(made);
            return made;
          },
          (error: unknown) => {
            const existing = existingFolder(error);
            if (existing) return existing;
            throw refusal(error, texts.folderName, name);
          },
        );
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
    return appendAll(api, {
      file,
      location,
      offset: item.sent,
      chunkSize: this.#chunkSize,
      retries: this.#retries,
      retryDelay: this.#retryDelay,
      signal,
      onOffset: (offset) => {
        this.#sent(item, offset);
        this.#changed();
      },
      // The upload expired or was dropped: a retry starts a new one.
      onGone: () => {
        item.location = null;
        this.#sent(item, 0);
      },
    });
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
