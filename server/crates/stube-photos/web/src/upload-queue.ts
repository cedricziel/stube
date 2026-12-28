/**
 * The web upload queue of Photos (change `photos-web-upload`, design D2 to D6): check the
 * destination once per batch, then per file hash, look up, upload, create and, for an album, add.
 * It lives in module scope, so it goes on when every Photos window is closed.
 */
import { type ApiAccess, type ProgressState, ProblemError } from "@stube/sdk";
import {
  appendAll,
  createUpload,
  deleteUpload,
  INSUFFICIENT_STORAGE,
  noSpaceMessage,
  send,
  uploadOffset,
} from "@stube/upload";
import { addToAlbum, retriesWithSameKey } from "./albums.ts";
import {
  accepted,
  findDestination,
  homeRoot,
} from "./upload-destination.ts";

export type UploadState =
  | "queued"
  /** Waits for "Upload anyway": the home space is shared. */
  | "held"
  | "uploading"
  | "adding"
  | "done"
  | "failed"
  | "cancelled";

export interface UploadItem {
  readonly id: string;
  readonly name: string;
  readonly size: number;
  /** The album it is also added to. */
  readonly album: string | null;
  /** Bytes the server holds. */
  readonly sent: number;
  readonly state: UploadState;
  /** Why it failed, or what is worth saying about a finished one. */
  readonly note: string | null;
  readonly retryable: boolean;
  /** How much of the file has been read, from 0 to 1, until its first byte is sent. */
  readonly preparing: number | null;
}

export interface UploadHost {
  readonly api: ApiAccess;
  progress(taskId: string, state: ProgressState | null): void;
}

export interface UploadOptions {
  readonly hash: (
    file: File,
    signal: AbortSignal,
    onRead?: (fraction: number) => void,
  ) => Promise<string | null>;
  readonly now?: () => number;
  readonly pause?: (ms: number, signal: AbortSignal) => Promise<void>;
  readonly retryDelay?: (attempt: number) => number;
}

interface Batch {
  readonly album: string | null;
  /** The person said "Upload anyway". */
  acknowledged: boolean;
  /** The check's answer; dropped when it fails, so a retry asks again. */
  folder: Promise<string | null> | null;
}

interface Item {
  readonly id: string;
  readonly file: File;
  readonly batch: Batch;
  sent: number;
  state: UploadState;
  note: string | null;
  retryable: boolean;
  controller: AbortController;
  hash: string | null;
  preparing: number | null;
  location: string | null;
  blob: string | null;
  /** The bytes are in the library; only an album step is left. */
  saved: boolean;
  createKey: string;
  /** The folder `createKey` was sent with. */
  parent: string | null;
  addKey: string;
  /** Its asset is already waited for. */
  watched: boolean;
}

const TASK = "photos-upload";
const PARALLEL = 3;
const CHUNK = 8 * 1024 * 1024;
/** How long an upload may take to show up in the library before the album step gives up. */
const ASSET_WAIT = 2 * 60_000;
/** The most hashes one lookup takes. */
const LOOKUP_MAX = 1000;
const KNOWN = "Already in your library";
const SWITCHED =
  "You switched to another account or household. Reload this page, then choose the files again.";
const UNKNOWN = "Could not check where to upload. Try again.";

/** A failure the queue words itself. */
class Stop extends Error {
  readonly retryable: boolean;
  constructor(message: string, retryable = true) {
    super(message);
    this.retryable = retryable;
  }
}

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

const full = (error: unknown): error is ProblemError =>
  error instanceof ProblemError && error.type === INSUFFICIENT_STORAGE;

function why(error: unknown): string {
  if (error instanceof Stop) return error.message;
  if (!(error instanceof ProblemError)) return "The connection was lost";
  if (error.type === INSUFFICIENT_STORAGE) return noSpaceMessage(error);
  if (error.status === 413) return "Too large";
  return error.title;
}

export class UploadQueue {
  readonly #options: UploadOptions;
  #host: UploadHost | null = null;
  #page: { readonly home: string | null } | null = null;
  readonly #items: Item[] = [];
  #running = 0;
  #next = 0;
  /** The hashes being uploaded now, so that a second copy waits for the first. */
  readonly #sending = new Map<string, Promise<boolean>>();
  #view: readonly UploadItem[] | null = null;
  readonly #listeners = new Set<() => void>();
  #idle: (() => void)[] = [];
  readonly #landed = new Set<() => void>();

  constructor(options: UploadOptions) {
    this.#options = options;
  }

  attach(host: UploadHost): void {
    this.#host = host;
  }

  get items(): readonly UploadItem[] {
    this.#view ??= this.#items.map((item) => ({
      id: item.id,
      name: item.file.name,
      size: item.file.size,
      album: item.batch.album,
      sent: item.sent,
      state: item.state,
      note: item.note,
      retryable: item.retryable,
      preparing: item.preparing,
    }));
    return this.#view;
  }

  /** Whether something would be lost by leaving the page. */
  get busy(): boolean {
    return this.#items.some((item) =>
      ["queued", "held", "uploading", "adding"].includes(item.state),
    );
  }

  subscribe(cb: () => void): () => void {
    this.#listeners.add(cb);
    return () => this.#listeners.delete(cb);
  }

  /** Tells when photos of a settled batch have appeared in the library. */
  onLanded(cb: () => void): () => void {
    this.#landed.add(cb);
    return () => this.#landed.delete(cb);
  }

  add(files: readonly File[], { album }: { album?: string } = {}): void {
    // Finished rows make room for this batch; failed ones stay, with their Retry.
    if (!this.busy)
      this.#items.splice(
        0,
        this.#items.length,
        ...this.#items.filter((item) => item.state === "failed"),
      );
    const batch: Batch = {
      album: album ?? null,
      acknowledged: false,
      folder: null,
    };
    for (const file of files) {
      const ok = accepted(file);
      this.#next += 1;
      const refused = !ok
        ? "Not a photo or video that Photos can show"
        : file.size === 0
          ? "This file is empty"
          : this.#page
            ? null
            : UNKNOWN;
      this.#items.push({
        id: `photo-${String(this.#next)}`,
        file,
        batch,
        sent: 0,
        state: refused ? "failed" : "queued",
        note: refused,
        retryable: ok && file.size > 0,
        controller: new AbortController(),
        hash: null,
        preparing: null,
        location: null,
        blob: null,
        saved: false,
        createKey: `"${crypto.randomUUID()}"`,
        parent: null,
        addKey: crypto.randomUUID(),
        watched: false,
      });
    }
    this.#pump();
  }

  /**
   * The home space this page belongs to; only the first answer counts, for as long as the page
   * lives. `null` when the session had already moved to another household than the page's.
   */
  usePageHome(root: string | null): void {
    this.#page ??= { home: root };
  }

  /**
   * Refuses to go on in another household than the page's: a switch in another tab keeps the
   * session, so the queue would otherwise upload into the household switched to.
   */
  async #sameHome(api: ApiAccess, signal: AbortSignal): Promise<void> {
    if (!this.#page) throw new Stop(UNKNOWN);
    if ((await homeRoot(api, signal)) !== this.#page.home)
      throw new Stop(SWITCHED, false);
  }

  /** What the server refused after a switch says nothing useful; the switch does. */
  async #reason(
    api: ApiAccess,
    error: unknown,
    signal: AbortSignal,
  ): Promise<unknown> {
    if (!(error instanceof ProblemError)) return error;
    try {
      await this.#sameHome(api, signal);
    } catch (switched) {
      if (switched instanceof Stop) return switched;
    }
    return error;
  }

  uploadAnyway(): void {
    for (const item of this.#items) {
      if (item.state !== "held") continue;
      item.batch.acknowledged = true;
      item.state = "queued";
    }
    this.#pump();
  }

  cancelHeld(): void {
    for (const item of this.#items)
      if (item.state === "held") item.state = "cancelled";
    this.#pump();
  }

  retry(id: string): void {
    const item = this.#items.find((i) => i.id === id);
    if (item?.state !== "failed" || !item.retryable) return;
    item.state = "queued";
    item.note = null;
    // The folder may have been shared since the batch's check, so a create asks again.
    if (!item.saved) item.batch.folder = null;
    item.controller = new AbortController();
    this.#pump();
  }

  cancel(id: string): void {
    const item = this.#items.find((i) => i.id === id);
    if (!item || item.state === "done" || item.state === "cancelled") return;
    item.state = "cancelled";
    item.preparing = null;
    item.note = item.saved ? "In your library, not in the album" : null;
    item.controller.abort();
    const api = this.#host?.api;
    if (api && item.location && !item.blob)
      void deleteUpload(api, item.location).catch(() => undefined);
    this.#pump();
  }

  /** Takes what is over off the list; failed uploads go too, with their Retry. */
  clear(): void {
    const api = this.#host?.api;
    for (const item of this.#items)
      if (api && item.state === "failed" && item.location && !item.blob)
        void deleteUpload(api, item.location).catch(() => undefined);
    this.#items.splice(
      0,
      this.#items.length,
      ...this.#items.filter(
        (item) => !["done", "failed", "cancelled"].includes(item.state),
      ),
    );
    this.#pump();
  }

  /** Settles once nothing runs and nothing more starts by itself. */
  idle(): Promise<void> {
    if (this.#settled()) return Promise.resolve();
    return new Promise((resolve) => this.#idle.push(resolve));
  }

  #settled(): boolean {
    return this.#running === 0 && !this.#items.some((i) => i.state === "queued");
  }

  #pump(): void {
    while (this.#running < PARALLEL) {
      const item = this.#items.find((i) => i.state === "queued");
      if (!item) break;
      this.#running += 1;
      item.state = "uploading";
      void this.#run(item).finally(() => {
        this.#running -= 1;
        this.#pump();
      });
    }
    this.#changed();
    if (this.#settled()) {
      void this.#watchSaved();
      for (const resolve of this.#idle.splice(0)) resolve();
    }
  }

  /**
   * A photo is in the library a little after its file is created, and the shell may send no events:
   * the batch's new hashes are looked up with growing pauses until their assets exist. It runs
   * behind the rows, which are done; leaving the page loses nothing.
   */
  async #watchSaved(): Promise<void> {
    const api = this.#host?.api;
    // A file that no create was sent for was in the library before.
    const fresh = this.#items.filter(
      (item) => item.saved && item.parent !== null && !item.watched,
    );
    const pending = new Set<string>();
    for (const item of fresh) {
      item.watched = true;
      if (item.hash) pending.add(item.hash);
    }
    if (!api || pending.size === 0) return;
    const now = this.#options.now ?? (() => Date.now());
    const pause = this.#options.pause ?? sleep;
    const { signal } = new AbortController();
    const deadline = now() + ASSET_WAIT;
    for (let wait = 1000; ; wait *= 2) {
      // A look that fails is one of many; the next one asks again.
      const found = await this.#lookUp(api, [...pending], signal).catch(
        (): Record<string, string> => ({}),
      );
      const appeared = [...pending].filter((hash) => found[hash]);
      for (const hash of appeared) pending.delete(hash);
      if (appeared.length > 0) for (const cb of this.#landed) cb();
      if (pending.size === 0 || now() >= deadline) return;
      await pause(Math.min(wait, 16_000), signal);
    }
  }

  #changed(): void {
    this.#view = null;
    const open = this.#items.filter(
      (i) => !["cancelled", "failed", "held"].includes(i.state),
    );
    const left = open.filter((i) => i.state !== "done").length;
    this.#host?.progress(
      TASK,
      left === 0
        ? null
        : {
            label: `Uploading ${String(left)} ${left === 1 ? "photo" : "photos"}`,
            done: open.reduce((sum, i) => sum + i.sent, 0),
            total: open.reduce((sum, i) => sum + i.file.size, 0),
          },
    );
    for (const cb of this.#listeners) cb();
  }

  async #run(item: Item): Promise<void> {
    const { signal } = item.controller;
    try {
      const api = this.#host?.api;
      if (!api) throw new Error("no host");
      if (!item.saved) await this.#save(api, item, signal);
      if (item.state === "held") return;
      if (item.batch.album) await this.#addToAlbum(api, item, signal);
      signal.throwIfAborted();
      item.state = "done";
      item.sent = item.file.size;
    } catch (caught) {
      const api = this.#host?.api;
      const error = api
        ? await this.#reason(api, caught, signal)
        : caught;
      if (signal.aborted) return;
      item.state = "failed";
      item.note = why(error);
      item.retryable = !(error instanceof Stop) || error.retryable;
      // A full disk takes nothing else either: what still waits is not tried.
      if (full(error))
        for (const other of this.#items)
          if (other.state === "queued") {
            other.state = "failed";
            other.note = why(error);
          }
    } finally {
      item.preparing = null;
    }
  }

  async #save(api: ApiAccess, item: Item, signal: AbortSignal): Promise<void> {
    // A new check may make a folder, which may not happen in another household.
    if (!item.batch.folder) await this.#sameHome(api, signal);
    const parent = await this.#folder(api, item.batch);
    signal.throwIfAborted();
    if (parent === null) {
      // The answer is the batch's: what still waits is held too, not checked again.
      for (const other of this.#items)
        if (other.batch === item.batch && other.state === "queued")
          other.state = "held";
      item.state = "held";
      return;
    }
    item.hash ??= await this.#hash(item, signal);
    const { hash } = item;
    // Hashing takes long enough for a switch, and the lookup answers for the household of now.
    await this.#sameHome(api, signal);
    signal.throwIfAborted();
    if (hash === null) {
      await this.#send(api, item, parent, signal);
      return;
    }
    for (let first; (first = this.#sending.get(hash)); ) {
      if (await first) {
        this.#known(item);
        return;
      }
      signal.throwIfAborted();
    }
    let settle: (sent: boolean) => void = () => undefined;
    this.#sending.set(
      hash,
      new Promise((resolve) => (settle = resolve)),
    );
    let sent = false;
    try {
      if (await this.#assetOf(api, hash, signal)) this.#known(item);
      else await this.#send(api, item, parent, signal);
      sent = true;
    } finally {
      this.#sending.delete(hash);
      settle(sent);
    }
  }

  /** Reading a large file takes long, so how far it is is reported, a percent at a time. */
  #hash(item: Item, signal: AbortSignal): Promise<string | null> {
    item.preparing = 0;
    this.#changed();
    return this.#options.hash(item.file, signal, (fraction) => {
      const next = Math.floor(fraction * 100) / 100;
      if (signal.aborted || next === item.preparing) return;
      item.preparing = next;
      this.#changed();
    });
  }

  #known(item: Item): void {
    item.saved = true;
    item.note = KNOWN;
  }

  /** The folder of the batch, checked once; null while the person has not agreed to it. */
  #folder(
    api: ApiAccess,
    batch: Batch,
  ): Promise<string | null> {
    batch.folder ??= findDestination(api, {
      acknowledged: batch.acknowledged,
      // The batch's check outlives the file that happens to start it.
      signal: new AbortController().signal,
    }).then(
      (found) => {
        if (found === "shared_home") {
          batch.folder = null;
          return null;
        }
        if (found === "no_home") {
          batch.folder = null;
          throw new Stop("You have no home space to upload to", false);
        }
        return found.folder;
      },
      (error: unknown) => {
        batch.folder = null;
        throw error;
      },
    );
    return batch.folder;
  }

  async #assetOf(
    api: ApiAccess,
    hash: string,
    signal: AbortSignal,
  ): Promise<string | null> {
    return (await this.#lookUp(api, [hash], signal))[hash] ?? null;
  }

  /** The assets that exist, by hash. */
  async #lookUp(
    api: ApiAccess,
    hashes: readonly string[],
    signal: AbortSignal,
  ): Promise<Record<string, string>> {
    const all: Record<string, string> = {};
    for (let at = 0; at < hashes.length; at += LOOKUP_MAX) {
      const response = await send(api, "/api/photos/v1/assets/lookup", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ blake3: hashes.slice(at, at + LOOKUP_MAX) }),
        signal,
      });
      const { found } = (await response.json()) as {
        found: Record<string, string>;
      };
      Object.assign(all, found);
    }
    return all;
  }

  async #send(
    api: ApiAccess,
    item: Item,
    parent: string,
    signal: AbortSignal,
  ): Promise<void> {
    const { file } = item;
    if (!item.blob) {
      let offset = 0;
      if (item.location)
        offset = await uploadOffset(api, item.location, signal).catch(() => {
          item.location = null;
          return 0;
        });
      item.location ??= await createUpload(api, file.size, item.hash, signal);
      item.blob = await appendAll(api, {
        file,
        location: item.location,
        offset,
        chunkSize: CHUNK,
        retries: 8,
        retryDelay:
          this.#options.retryDelay ??
          ((attempt) => Math.min(30_000, 1000 * 2 ** attempt)),
        signal,
        onOffset: (at) => {
          item.sent = at;
          if (at > 0) item.preparing = null;
          this.#changed();
        },
        onGone: () => {
          item.location = null;
          item.sent = 0;
        },
      });
    }
    item.hash ??= item.blob;
    // The transfer may have taken long enough for a switch.
    await this.#sameHome(api, signal);
    // Another folder is another body, which may not go under the same key.
    if (item.parent && item.parent !== parent)
      item.createKey = `"${crypto.randomUUID()}"`;
    item.parent = parent;
    try {
      await send(api, "/api/files/v1/files", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          "idempotency-key": item.createKey,
        },
        body: JSON.stringify({
          parent,
          name: file.name,
          blob: item.blob,
          ...(file.type ? { media_type: file.type } : {}),
          on_conflict: "rename",
          modified_at: new Date(file.lastModified).toISOString(),
        }),
        signal,
      });
    } catch (error) {
      // The server stores a definite refusal under the key; only a new one asks again.
      if (!retriesWithSameKey(error))
        item.createKey = `"${crypto.randomUUID()}"`;
      // The answer for a blob the server no longer holds: a retry sends the bytes again.
      if (error instanceof ProblemError && error.status === 404) {
        item.blob = null;
        item.location = null;
        item.sent = 0;
      }
      throw error;
    }
    item.saved = true;
  }

  async #addToAlbum(
    api: ApiAccess,
    item: Item,
    signal: AbortSignal,
  ): Promise<void> {
    const album = item.batch.album;
    if (!album || !item.hash) return;
    item.state = "adding";
    this.#changed();
    const now = this.#options.now ?? (() => Date.now());
    const pause = this.#options.pause ?? sleep;
    const deadline = now() + ASSET_WAIT;
    let asset = await this.#assetOf(api, item.hash, signal);
    for (let wait = 1000; !asset && now() < deadline; wait *= 2) {
      await pause(Math.min(wait, 16_000), signal);
      signal.throwIfAborted();
      asset = await this.#assetOf(api, item.hash, signal);
    }
    if (!asset) throw new Stop("Uploaded, not yet in the album");
    await this.#sameHome(api, signal);
    let skipped;
    try {
      ({ skipped } = await addToAlbum(api, album, [asset], item.addKey, signal));
    } catch (error) {
      if (!retriesWithSameKey(error)) item.addKey = crypto.randomUUID();
      if (
        error instanceof ProblemError &&
        (error.status === 403 || error.status === 404)
      )
        throw new Stop("Uploaded, but you can’t add to this album");
      throw error;
    }
    if (skipped.some((s) => s.reason !== "already-present")) {
      item.addKey = crypto.randomUUID();
      throw new Stop("Uploaded, but it could not be added to the album");
    }
  }
}
