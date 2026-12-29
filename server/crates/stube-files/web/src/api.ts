/**
 * Files REST calls (files design D21, spec `files-tree`), through the window's `ctx.api.fetch`.
 * Hand-typed from the specs until the generated client covers `/api/files/v1`.
 */
import { type ApiAccess, ProblemError } from "@stube/sdk";
import { createApiClient } from "@stube/sdk/client";
import type { paths } from "@stube/sdk/openapi";
import type { Share } from "@stube/ui";
import { send } from "@stube/upload";
import type { SortKey } from "./format.ts";

export { allowed } from "@stube/ui";
export type { Share };

export interface Space {
  readonly id: string;
  readonly kind: "home" | "shared" | "orphaned";
  /** Null for a home space; clients show "Home". */
  readonly name: string | null;
  /** The space's root folder, a global id `stube:files:folder:<uuid>`. */
  readonly root: string;
  readonly state: string;
  /** Who a shared space is for; an older server does not say. */
  readonly audience?: "members" | "everyone";
}

export interface FileNode {
  /** A global id, `stube:files:file:<uuid>` or `stube:files:folder:<uuid>`. */
  readonly id: string;
  readonly kind: "file" | "folder";
  readonly name: string;
  readonly size: number | null;
  readonly media_type: string | null;
  readonly modified_at: string;
  readonly modified_by: string | null;
  readonly version: number;
  /** The folder's global id; null when it cannot be seen. */
  readonly parent?: string | null;
  readonly origin: "managed" | "external";
  readonly blake3: string | null;
  /** False for entries of an unavailable mount; absent on path ancestors. */
  readonly available?: boolean;
  /**
   * What a folder holds, without and with a leading dot; only a listing says it. Each number
   * stops at 1000, which means 1000 or more.
   */
  readonly child_count?: { readonly shown: number; readonly hidden?: number };
  /** Whether the words on a scan were read; a listing says it, and only for a scan. */
  readonly scan_text?: ScanReading;
}

export type ScanReading = "waiting" | "read" | "partial" | "no-words" | "failed" | "off";

export interface Page<T> extends Paged<T> {
  /** The space's change state when the page was read. */
  readonly state: string;
}

export {
  appendUpload,
  send,
  startUpload,
  createUpload,
  deleteUpload,
  uploadOffset,
} from "@stube/upload";

const BASE = "/api/files/v1";

/**
 * The UUID at the end of a global id (`stube:files:folder:<uuid>`).
 *
 * REST paths take bare UUIDs (`Path<Uuid>`), while global ids stay in component state,
 * routes and drag/drop payloads.
 */
export function pathId(id: string): string {
  return id.slice(id.lastIndexOf(":") + 1);
}

/** A problem raised in the client, without a server answer. */
export const clientProblem = (title: string, detail: string): ProblemError =>
  new ProblemError({ type: "about:blank", title, detail }, new Response(null, { status: 503 }));

/** The problem to show for a failed load; anything but a server problem is a lost connection. */
export const toProblem = (error: unknown): ProblemError =>
  error instanceof ProblemError
    ? error
    : clientProblem("Files could not be loaded", "Check your connection and try again.");

async function get<T>(
  api: ApiAccess,
  path: string,
  signal: AbortSignal,
): Promise<T> {
  return (await (await send(api, path, { signal })).json()) as T;
}

export async function post(
  api: ApiAccess,
  path: string,
  body: unknown,
  signal: AbortSignal,
  method: "POST" | "PATCH" = "POST",
  headers: Readonly<Record<string, string>> = {},
): Promise<Response> {
  return send(api, path, {
    method,
    headers: { "content-type": "application/json", ...headers },
    body: JSON.stringify(body),
    signal,
  });
}

export async function listSpaces(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<readonly Space[]> {
  const { items } = await get<{ items: readonly Space[] }>(
    api,
    `${BASE}/spaces`,
    signal,
  );
  return items;
}

export function getNode(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
): Promise<FileNode> {
  return get(api, `${BASE}/nodes/${pathId(id)}`, signal);
}

/** How a listing is asked for: 200 rows a page, folders first. */
const childrenOf = (folder: string, sort: string, descending: boolean): string =>
  `${BASE}/folders/${pathId(folder)}/children?sort=${sort}&order=${descending ? "desc" : "asc"}`;

/** One page of a folder in the server's order, from its start without a `cursor`. */
export function listPage(
  api: ApiAccess,
  folder: string,
  { sort, descending }: { readonly sort: string; readonly descending: boolean },
  cursor: string | null,
  signal: AbortSignal,
): Promise<Page<FileNode>> {
  return readPage(api, childrenOf(folder, sort, descending), cursor, signal);
}

/** A child and the one before it, null for the first; undefined when that is not known. */
export interface PlacedNode extends FileNode {
  readonly previous?: string | null;
}

/** The most ids one request to place children takes. */
export const MAX_PLACED = 100;

/** Those of `ids` that are in the folder, each with the child it stands after. */
export async function placeChildren(
  api: ApiAccess,
  folder: string,
  ids: readonly string[],
  { sort, descending }: { readonly sort: SortKey; readonly descending: boolean },
  signal: AbortSignal,
): Promise<readonly PlacedNode[]> {
  const { data } = await createApiClient<paths>(api).GET(
    "/api/files/v1/folders/{id}/children/placed",
    {
      params: {
        path: { id: pathId(folder) },
        query: {
          ids: ids.map(pathId).join(","),
          sort,
          order: descending ? "desc" : "asc",
        },
      },
      signal,
    },
  );
  // The document names no values for `kind` and `origin`, and leaves out what can be null.
  return data.items as readonly PlacedNode[];
}

/**
 * Every child of a folder, folders first, by name, following the cursor to the last page, with
 * the space's change state when the first page was read. A screen shows a `Listing` instead.
 */
export async function listChildren(
  api: ApiAccess,
  folder: string,
  signal: AbortSignal,
): Promise<{ items: FileNode[]; state: string }> {
  const { items, first } = await listAll<Page<FileNode>>(
    api,
    childrenOf(folder, "name", false),
    signal,
  );
  return { items, state: first.state };
}

/**
 * The folders in a folder, by name. Folders come first, so this stops at the first page that
 * holds a file.
 */
export async function listFolders(
  api: ApiAccess,
  folder: string,
  signal: AbortSignal,
): Promise<readonly FileNode[]> {
  const folders: FileNode[] = [];
  let cursor: string | null = null;
  do {
    const page = await listPage(
      api,
      folder,
      { sort: "name", descending: false },
      cursor,
      signal,
    );
    const found = page.items.filter(({ kind }) => kind === "folder");
    folders.push(...found);
    cursor = found.length < page.items.length ? null : page.next_cursor;
  } while (cursor !== null);
  return folders;
}

/** The children of a folder that the server takes for `name`, whatever its case. */
export async function childrenNamed(
  api: ApiAccess,
  folder: string,
  name: string,
  signal: AbortSignal,
): Promise<readonly FileNode[]> {
  const path = `${childrenOf(folder, "name", false)}&name=${encodeURIComponent(name)}`;
  return (await readPage<Page<FileNode>>(api, path, null, signal)).items;
}

/** What changed in a space since a state (spec `files-sync`), as global ids. */
export interface Changes {
  readonly created: readonly string[];
  readonly updated: readonly string[];
  readonly destroyed: readonly string[];
  readonly new_state: string;
  readonly has_more: boolean;
}

export function getChanges(
  api: ApiAccess,
  space: string,
  since: string,
  signal: AbortSignal,
): Promise<Changes> {
  return get(
    api,
    `${BASE}/spaces/${pathId(space)}/changes?since=${encodeURIComponent(since)}&max_changes=500`,
    signal,
  );
}

/** An external mount's attachment, as household admins see it (spec `external-mounts`). */
export interface Mount {
  /** `stube:files:mount:<uuid>`. */
  readonly id: string;
  /** The server's name for the mounted folder; never its path. */
  readonly config_id: string;
  /** The folder that represents the mount. */
  readonly folder: string;
  readonly state: "scanning" | "ready" | "unavailable" | "removal_held" | "detaching";
  /** Removals a scan holds back until an admin confirms this exact count. */
  readonly held_removals: number | null;
  /** The root came back as another disk; a scan waits for an admin to accept it. */
  readonly root_changed: boolean;
  readonly last_scan_at: string | null;
  /** What keeps the mount from working; null while nothing does. */
  readonly problem:
    | "not_allowed"
    | "server_folder"
    | "missing"
    | "unreadable"
    | "empty"
    | "replaced"
    | "scan_failed"
    | null;
  /** The files and folders found in it so far. */
  readonly entries: number;
  /** Null before the first full scan and while one runs. */
  readonly last_scan: MountScan | null;
}

/** What a full scan left out. */
export interface MountScan {
  readonly skipped_symlinks: number;
  readonly skipped_special: number;
  readonly skipped_other_filesystems: number;
  readonly skipped_invalid_names: number;
  readonly skipped_too_deep: number;
}

/** A folder of the server that this household may attach. */
export interface AvailableMount {
  readonly config_id: string;
  /** The name a server admin gave it, else `config_id`. */
  readonly label: string;
  readonly attached: boolean;
}

export async function listMounts(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<readonly Mount[]> {
  const { items } = await get<{ items: readonly Mount[] }>(
    api,
    `${BASE}/mounts`,
    signal,
  );
  return items;
}

export async function listAvailableMounts(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<readonly AvailableMount[]> {
  const { items } = await get<{ items: readonly AvailableMount[] }>(
    api,
    `${BASE}/mounts/available`,
    signal,
  );
  return items;
}

/** Shows a folder of the server as the folder `name` in `parent`. */
export async function attachMount(
  api: ApiAccess,
  body: { readonly config_id: string; readonly parent: string; readonly name: string },
  key: string,
  signal: AbortSignal,
): Promise<void> {
  await post(api, `${BASE}/mounts`, body, signal, "POST", { "Idempotency-Key": key });
}

/** What a scan request may decide: another disk in the folder's place, or held removals. */
export type ScanRequest =
  | { readonly accept_new_root: true }
  | { readonly confirm_removals: number }
  | Readonly<Record<string, never>>;

/** Starts a full scan. On an unavailable mount, `{}` looks whether its folder is back. */
export async function scanMount(
  api: ApiAccess,
  mount: string,
  body: ScanRequest,
  signal: AbortSignal,
): Promise<void> {
  // Mounts are the one Files path that takes the global id; a bare UUID is answered with a 404.
  await post(api, `${BASE}/mounts/${mount}/scan`, body, signal);
}

/** Takes a mount out of Files; the files on the disk stay. */
export async function detachMount(
  api: ApiAccess,
  mount: string,
  signal: AbortSignal,
): Promise<void> {
  await send(api, `${BASE}/mounts/${mount}`, {
    method: "DELETE",
    headers: { "Idempotency-Key": newKey() },
    signal,
  });
}

/** The node's ancestors, from the highest one the caller can view down to its parent. */
export async function getPath(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
): Promise<readonly FileNode[]> {
  const { items } = await get<{ items: readonly FileNode[] }>(
    api,
    `${BASE}/nodes/${pathId(id)}/path`,
    signal,
  );
  return items.filter((node) => node.id !== id);
}

/** The account's Files settings (files design D17). */
export interface FilesSettings {
  readonly default_view: "list" | "grid";
  readonly show_hidden: boolean;
  readonly sort: "name" | "modified" | "size";
}

export const DEFAULT_SETTINGS: FilesSettings = {
  default_view: "list",
  show_hidden: false,
  sort: "name",
};

/** The account's settings, or the defaults when they cannot be read. */
export async function getSettings(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<FilesSettings> {
  try {
    const { account } = await get<{ account: Partial<FilesSettings> }>(
      api,
      "/api/v1/settings/files",
      signal,
    );
    return { ...DEFAULT_SETTINGS, ...account };
  } catch (error) {
    if (signal.aborted) throw error;
    return DEFAULT_SETTINGS;
  }
}

/** Whether the household's scanned PDFs are read for their printed words. */
export async function getReadScans(api: ApiAccess, signal: AbortSignal): Promise<boolean> {
  const { household } = await get<{ household: { read_scans?: boolean } }>(
    api,
    "/api/v1/settings/files",
    signal,
  );
  return household.read_scans !== false;
}

export async function setReadScans(
  api: ApiAccess,
  on: boolean,
  signal: AbortSignal,
): Promise<void> {
  await post(api, "/api/v1/settings/files/household", { read_scans: on }, signal, "PATCH");
}

interface Paged<T> {
  readonly items: readonly T[];
  readonly next_cursor: string | null;
}

function readPage<P>(
  api: ApiAccess,
  path: string,
  cursor: string | null,
  signal: AbortSignal,
): Promise<P> {
  const from = cursor === null ? "" : `&cursor=${encodeURIComponent(cursor)}`;
  return get(api, `${path}${path.includes("?") ? "&" : "?"}limit=200${from}`, signal);
}

/** Every page of a listing that pages by `next_cursor`, 200 at a time, and its first page. */
async function listAll<P extends Paged<unknown>>(
  api: ApiAccess,
  path: string,
  signal: AbortSignal,
): Promise<{ items: P["items"][number][]; first: P }> {
  const first = await readPage<P>(api, path, null, signal);
  const items = [...first.items];
  for (let cursor = first.next_cursor; cursor !== null; ) {
    const page = await readPage<P>(api, path, cursor, signal);
    items.push(...page.items);
    cursor = page.next_cursor;
  }
  return { items, first };
}

export function listSharedWithMe(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<Share[]> {
  return listAll<Paged<Share>>(api, "/api/v1/shares?subject=me", signal).then(
    ({ items }) => items,
  );
}

/** A trashed node of a space (spec `files-trash`). */
export interface TrashedNode extends FileNode {
  /** Space-relative, as far as the caller can view it. */
  readonly original_path: string;
  readonly trashed_at: string;
  readonly trashed_by: string | null;
  readonly purge_at: string;
}

/** One page of a space's trash, what was trashed last first. */
export function trashPage(
  api: ApiAccess,
  space: string,
  cursor: string | null,
  signal: AbortSignal,
): Promise<Paged<TrashedNode>> {
  return readPage(api, `${BASE}/spaces/${pathId(space)}/trash`, cursor, signal);
}

/** An ActivityStreams activity as the core's feed renders it. */
export interface Activity {
  readonly type: "Create" | "Update" | "Delete" | "Add" | "Remove" | "Move";
  readonly actor: { readonly id: string; readonly name?: string };
  /** The node acted on; a folder's feed also holds its children's trash, restore and moves. */
  readonly object: { readonly id: string; readonly name?: string };
  readonly published: string;
}

/** The newest activities about one object. */
export async function recentActivity(
  api: ApiAccess,
  object: string,
  signal: AbortSignal,
): Promise<readonly Activity[]> {
  const { orderedItems } = await get<{ orderedItems: readonly Activity[] }>(
    api,
    `/api/v1/activity?object=${encodeURIComponent(object)}&limit=5`,
    signal,
  );
  return orderedItems;
}

/** Creates a file from a completed upload's blob (spec `files-content`). */
export async function createFile(
  api: ApiAccess,
  body: {
    readonly parent: string;
    readonly name: string;
    readonly blob: string;
    readonly media_type?: string;
    readonly on_conflict: "fail" | "rename" | "replace";
    readonly private_home_only?: true;
    readonly modified_at?: string;
  },
  signal: AbortSignal,
  key?: string,
): Promise<FileNode> {
  const response = await post(
    api,
    `${BASE}/files`,
    body,
    signal,
    "POST",
    key ? { "Idempotency-Key": key } : {},
  );
  return (await response.json()) as FileNode;
}

const NAME_CONFLICT = "urn:stube:problem:files:name-conflict";

/** Creates the folder `name` in `parent`; answers its id. A taken name is a `name-conflict`. */
export async function createFolder(
  api: ApiAccess,
  parent: string,
  name: string,
  signal: AbortSignal,
  guard?: { key: string },
): Promise<string> {
  const response = await post(
    api,
    `${BASE}/folders`,
    { parent, name, ...(guard && { private_home_only: true }) },
    signal,
    "POST",
    guard ? { "Idempotency-Key": guard.key } : {},
  );
  return ((await response.json()) as { id: string }).id;
}

/** The id of the folder `name` in `parent`, created unless it exists. */
export async function ensureFolder(
  api: ApiAccess,
  parent: string,
  name: string,
  signal: AbortSignal,
): Promise<string> {
  try {
    return await createFolder(api, parent, name, signal);
  } catch (error) {
    const existing = existingFolder(error);
    if (existing) return existing;
    throw error;
  }
}

/** The folder that already has the name `error` refused; undefined when a file blocks it. */
export function existingFolder(error: unknown): string | undefined {
  // A conflict names the existing sibling's global id (spec `files-tree`), a file or a folder.
  const existing: unknown =
    error instanceof ProblemError && error.type === NAME_CONFLICT
      ? error.extensions["existing"]
      : undefined;
  return typeof existing === "string" && existing.startsWith("stube:files:folder:")
    ? existing
    : undefined;
}

/** A fresh `Idempotency-Key` value, quoted as the shell and the hosts make theirs. */
export const newKey = (): string => `"${crypto.randomUUID()}"`;

/**
 * Moves a node into `parent` (spec `files-tree`, "Rename and move"); a taken name fails. A `key`
 * repeats an earlier attempt: the server answers it again instead of moving twice.
 */
export async function moveNode(
  api: ApiAccess,
  id: string,
  parent: string,
  signal: AbortSignal,
  key?: string,
): Promise<void> {
  await post(
    api,
    `${BASE}/nodes/${pathId(id)}`,
    { parent },
    signal,
    "PATCH",
    key === undefined ? {} : { "Idempotency-Key": key },
  );
}

/** Renames a node in place. */
export async function renameNode(
  api: ApiAccess,
  id: string,
  name: string,
  signal: AbortSignal,
): Promise<void> {
  await post(
    api,
    `${BASE}/nodes/${pathId(id)}`,
    { name },
    signal,
    "PATCH",
  );
}

/** Moves a node to its space's trash. */
export async function trashNode(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
): Promise<void> {
  await send(api, `${BASE}/nodes/${pathId(id)}`, {
    method: "DELETE",
    signal,
  });
}

/** Copies a node into `parent`; a taken name gets a free ` (n)` suffix. */
export async function copyNode(
  api: ApiAccess,
  id: string,
  parent: string,
  signal: AbortSignal,
): Promise<void> {
  await post(
    api,
    `${BASE}/nodes/${pathId(id)}/copy`,
    { parent, on_conflict: "rename" },
    signal,
  );
}

/** A file's bytes; `inline` asks for a type the browser may show in place (files design D7). */
export async function fileContent(
  api: ApiAccess,
  id: string,
  inline: boolean,
  signal: AbortSignal,
): Promise<Response> {
  const query = inline ? "?disposition=inline" : "";
  return send(api, `${BASE}/files/${pathId(id)}/content${query}`, {
    headers: { accept: "*/*" },
    signal,
  });
}

/** The content route of a file, as `ctx.api` takes it. */
export function fileContentPath(id: string, inline: boolean): string {
  const query = inline ? "?disposition=inline" : "";
  return `${BASE}/files/${pathId(id)}/content${query}`;
}

/** Same-origin URL for a native image, audio or video element. */
export function fileContentUrl(
  api: ApiAccess,
  id: string,
  inline: boolean,
): string {
  return api.mediaUrl(fileContentPath(id, inline));
}

/** A module that opens files of `mime` at `route` (core `ClientSurface.open_with`). */
export interface Opener {
  readonly module: string;
  readonly name: string;
  readonly mime: string;
  readonly route: string;
}

interface UiModule {
  readonly id: string;
  readonly authorized: boolean;
  readonly bundle: object | null;
  readonly surface?: {
    readonly nav?: { readonly name: string } | null;
    readonly open_with: readonly { mime: string; route: string }[];
  };
}

/** What this session can open in its built web modules, in dock order. */
export async function listOpeners(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<Opener[]> {
  const { modules } = await get<{ modules: readonly UiModule[] }>(
    api,
    "/api/v1/ui/manifest",
    signal,
  );
  return modules.flatMap(({ id, authorized, bundle, surface }) =>
    authorized && bundle && surface
      ? surface.open_with.map((entry) => ({
          module: id,
          name: surface.nav?.name ?? id,
          ...entry,
        }))
      : [],
  );
}

const archivePath = (id: string): string =>
  `${BASE}/folders/${pathId(id)}/archive`;

/** Same-origin URL the browser downloads a folder's ZIP from. */
export function folderArchiveUrl(api: ApiAccess, id: string): string {
  return api.mediaUrl(archivePath(id));
}

/** A folder's visible subtree as one ZIP (files design D7). */
export function folderArchive(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
): Promise<Response> {
  return send(api, archivePath(id), {
    headers: { accept: "application/zip" },
    signal,
  });
}

export interface SavedVersion {
  readonly version: number;
  readonly replaced_at: string;
  readonly size: number;
  readonly saved_at?: string | null;
  readonly saved_by?: string | null;
}

export interface FileVersions {
  readonly content_etag: string;
  /** The present contents. Absent from a server that does not say who saved them. */
  readonly current?: Pick<SavedVersion, "size" | "saved_at" | "saved_by">;
  readonly previous: SavedVersion | null;
  /** Newest first. Absent from a server that keeps one previous save only. */
  readonly items?: readonly SavedVersion[];
  readonly next_cursor?: string | null;
  /** Every earlier save of this file is kept. */
  readonly keeps_all?: boolean;
}

export function versions(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
  cursor?: string,
): Promise<FileVersions> {
  const query = cursor ? `&cursor=${encodeURIComponent(cursor)}` : "";
  return get(api, `${BASE}/files/${pathId(id)}/versions?limit=200${query}`, signal);
}

export async function restoreVersion(
  api: ApiAccess,
  id: string,
  version: number,
  tag: string,
  key: string,
  signal: AbortSignal,
): Promise<FileVersions> {
  const response = await post(
    api,
    `${BASE}/files/${pathId(id)}/versions/${String(version)}/restore`,
    {},
    signal,
    "POST",
    { "If-Match": tag, "Idempotency-Key": key },
  );
  return (await response.json()) as FileVersions;
}

export interface FolderSyncReport {
  readonly state:
    "unknown" | "checked" | "pending" | "conflict" | "disconnected";
  readonly received_at: string | null;
  readonly stale: boolean;
}

export async function syncReport(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
): Promise<FolderSyncReport & {remaining:number}> {
  const started = performance.now();
  const response = await send(api, `${BASE}/folders/${pathId(id)}/sync-report`, {signal});
  const report = (await response.json()) as FolderSyncReport;
  // HTTP Date has second precision. Charge the full trip and round conservatively.
  const serverTime = Date.parse(response.headers.get("Date") ?? "");
  const remaining = Date.parse(report.received_at ?? "") + 120000 - serverTime - 1000 - (performance.now()-started);
  return {...report, remaining: Number.isFinite(remaining) ? Math.min(120000,remaining) : 0};
}

export interface SyncPairing {
  readonly pairing_id: string;
  /** The preset the member chose on the Mac. */
  readonly label: string;
  readonly received_at: string;
  readonly stale: boolean;
  readonly state: "reported" | "stop_requested" | "stopped";
  /** Milliseconds since the last contact when the list was read. */
  readonly age: number;
}

/** The Macs that reported for a Home folder. */
export async function syncPairings(
  api: ApiAccess,
  folder: string,
  signal: AbortSignal,
): Promise<readonly SyncPairing[]> {
  const response = await send(api, `${BASE}/folders/${pathId(folder)}/sync-pairings`, {signal});
  const { items } = (await response.json()) as { items: readonly SyncPairing[] };
  const now = Date.parse(response.headers.get("Date") ?? "") || Date.now();
  return items.map((item) => ({ ...item, age: Math.max(0, now - Date.parse(item.received_at)) }));
}

/** Asks one Mac to stop on its next check; answers the state the server holds. */
export async function stopSyncPairing(
  api: ApiAccess,
  folder: string,
  pairing: string,
  key: string,
  signal: AbortSignal,
): Promise<SyncPairing["state"]> {
  const response = await send(
    api,
    `${BASE}/folders/${pathId(folder)}/sync-pairings/${pairing}/stop`,
    { method: "POST", headers: { "Idempotency-Key": key }, signal },
  );
  return ((await response.json()) as { state: SyncPairing["state"] }).state;
}
