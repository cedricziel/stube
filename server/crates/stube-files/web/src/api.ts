/**
 * Files REST calls (files design D21, spec `files-tree`), through the generated client. Its types
 * come from the API document; a few are narrower here, where the document only says `string`.
 */
import { type ApiAccess, ProblemError } from "@stube/sdk";
import { inPageLanguage, type Share } from "@stube/ui";
import { send } from "@stube/upload";
import { clientOf, type Schemas } from "./client.ts";
import type { SortKey } from "./format.ts";

export { allowed } from "@stube/ui";
export type { Share };

/** A space. A home space has no name, and clients show "Home". */
export type Space = Readonly<Schemas["FilesSpace"]>;

type Node = Schemas["FilesNode"];

/** A file or a folder, by its global ID. */
export type FileNode = Readonly<
  Pick<
    Node,
    | "id"
    | "name"
    | "size"
    | "media_type"
    | "modified_at"
    | "modified_by"
    | "version"
    | "blake3"
    | "child_count"
    | "scan_text"
  > &
    // `parent` is null when it cannot be seen, and `available` false in an unavailable mount.
    Partial<Pick<Node, "parent" | "available" | "whole_space">> & {
      kind: "file" | "folder";
      origin: "managed" | "external";
      /** Set on the whole space of somebody else (`withOwner`), with their name when it is known. */
      shared_space?: { readonly owner: string | undefined };
    }
>;

/** The document names no values for `kind` and `origin`. */
const asNode = (node: Node): FileNode => node as FileNode;

export type ScanReading = Schemas["FilesScanReading"];

export interface Page<T> {
  readonly items: readonly T[];
  readonly next_cursor: string | null;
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

/**
 * The UUID at the end of a global id (`stube:files:folder:<uuid>`).
 *
 * REST paths take bare UUIDs (`Path<Uuid>`), while global ids stay in component state,
 * routes and drag/drop payloads.
 */
export function pathId(id: string): string {
  return id.slice(id.lastIndexOf(":") + 1);
}

/** The type of a problem that Files words itself, or of an answer that says nothing more. */
const OWN = "about:blank";

/** A problem raised in the client, without a server answer. */
export const clientProblem = (title: string, detail: string): ProblemError =>
  new ProblemError(
    { type: OWN, title, detail },
    new Response(null, { status: 503 }),
  );

/** Whether the server refused with this type of problem. */
export const refusedWith = (error: unknown, type: string): boolean =>
  error instanceof ProblemError && error.type === type;

/**
 * The problem to show for a failed load; anything but a server problem is a lost connection,
 * which `offline` tells. Both are in the language of the window.
 */
export const toProblem = (
  error: unknown,
  offline: { readonly title: string; readonly detail: string },
): ProblemError =>
  !(error instanceof ProblemError)
    ? clientProblem(offline.title, offline.detail)
    : error.type === OWN
      ? error
      : inPageLanguage(error);

export async function listSpaces(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<readonly Space[]> {
  const { data } = await clientOf(api).GET("/api/files/v1/spaces", { signal });
  return data.items;
}

export async function getNode(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
): Promise<FileNode> {
  const params = { path: { id: pathId(id) } };
  const { data } = await clientOf(api).GET("/api/files/v1/nodes/{id}", {
    params,
    signal,
  });
  return asNode(data);
}

interface Listed {
  readonly sort: SortKey;
  readonly descending: boolean;
  /** Only what the server takes for this name, whatever its case. */
  readonly name?: string;
}

/** One page of a folder in the server's order, from its start without a `cursor`. */
export async function listPage(
  api: ApiAccess,
  folder: string,
  { sort, descending, name }: Listed,
  cursor: string | null,
  signal: AbortSignal,
): Promise<Page<FileNode>> {
  const { data } = await clientOf(api).GET(
    "/api/files/v1/folders/{id}/children",
    {
      params: {
        path: { id: pathId(folder) },
        query: {
          sort,
          order: descending ? "desc" : "asc",
          ...(name !== undefined && { name }),
          ...from(cursor),
        },
      },
      signal,
    },
  );
  return { ...data, items: data.items.map(asNode) };
}

/** A child and the one before it, null for the first; undefined when that is not known. */
export type PlacedNode = FileNode & { readonly previous?: string | null };

/** The most ids one request to place children takes. */
export const MAX_PLACED = 100;

/** Those of `ids` that are in the folder, each with the child it stands after. */
export async function placeChildren(
  api: ApiAccess,
  folder: string,
  ids: readonly string[],
  {
    sort,
    descending,
  }: { readonly sort: SortKey; readonly descending: boolean },
  signal: AbortSignal,
): Promise<readonly PlacedNode[]> {
  const { data } = await clientOf(api).GET(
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
  let state: string | undefined;
  const items = await listAll(async (cursor) => {
    const page = await listPage(
      api,
      folder,
      { sort: "name", descending: false },
      cursor,
      signal,
    );
    state ??= page.state;
    return page;
  });
  return { items, state: state ?? "" };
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
  const page = await listPage(
    api,
    folder,
    { sort: "name", descending: false, name },
    null,
    signal,
  );
  return page.items;
}

/** What changed in a space since a state (spec `files-sync`), as global ids. */
export type Changes = Readonly<Schemas["FilesChanges"]>;

export async function getChanges(
  api: ApiAccess,
  space: string,
  since: string,
  signal: AbortSignal,
): Promise<Changes> {
  const params = {
    path: { id: pathId(space) },
    query: { since, max_changes: 500 },
  };
  const { data } = await clientOf(api).GET(
    "/api/files/v1/spaces/{id}/changes",
    { params, signal },
  );
  return data;
}

/** An external mount's attachment, as household admins see it (spec `external-mounts`). */
export type Mount = Readonly<
  Required<Omit<Schemas["MountItem"], "state" | "last_scan">> & {
    state: "scanning" | "ready" | "unavailable" | "removal_held" | "detaching";
    /** Null before the first full scan and while one runs. */
    last_scan: MountScan | null;
  }
>;

/** What a full scan left out. */
export type MountScan = Readonly<
  Pick<
    Schemas["MountScan"],
    | "skipped_symlinks"
    | "skipped_special"
    | "skipped_other_filesystems"
    | "skipped_invalid_names"
    | "skipped_too_deep"
  >
>;

/** A folder of the server that this household may attach. */
export type AvailableMount = Readonly<Schemas["AvailableMount"]>;

export async function listMounts(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<readonly Mount[]> {
  const { data } = await clientOf(api).GET("/api/files/v1/mounts", { signal });
  return data.items as readonly Mount[];
}

export async function listAvailableMounts(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<readonly AvailableMount[]> {
  const { data } = await clientOf(api).GET("/api/files/v1/mounts/available", {
    signal,
  });
  return data.items;
}

/** Shows a folder of the server as the folder `name` in `parent`. */
export async function attachMount(
  api: ApiAccess,
  body: {
    readonly config_id: string;
    readonly parent: string;
    readonly name: string;
  },
  key: string,
  signal: AbortSignal,
): Promise<void> {
  await clientOf(api).POST("/api/files/v1/mounts", {
    params: { header: keyed(key) },
    body,
    signal,
  });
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
  await clientOf(api).POST("/api/files/v1/mounts/{id}/scan", {
    params: { path: { id: mount } },
    body,
    signal,
  });
}

/** Lets apps such as Music read the files of a mount in the background, or stops them. */
export async function setMountReading(
  api: ApiAccess,
  mount: string,
  on: boolean,
  signal: AbortSignal,
): Promise<void> {
  const params = { path: { id: mount } };
  const body = { background_reading: on };
  await clientOf(api).PATCH("/api/files/v1/mounts/{id}", {
    params,
    body,
    signal,
  });
}

/** Takes a mount out of Files; the files on the disk stay. */
export async function detachMount(
  api: ApiAccess,
  mount: string,
  signal: AbortSignal,
): Promise<void> {
  const params = { path: { id: mount }, header: keyed(newKey()) };
  await clientOf(api).DELETE("/api/files/v1/mounts/{id}", { params, signal });
}

/** The node's ancestors, from the highest one the caller can view down to its parent. */
export async function getPath(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
): Promise<readonly FileNode[]> {
  const params = { path: { id: pathId(id) } };
  const { data } = await clientOf(api).GET("/api/files/v1/nodes/{id}/path", {
    params,
    signal,
  });
  // It holds only `id`, `kind`, `name` and, for a link, `whole_space`. Callers list it with the node itself and read no more.
  return data.items.filter((node) => node.id !== id) as readonly Pick<
    FileNode,
    "id" | "kind" | "name" | "whole_space"
  >[] as readonly FileNode[];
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

async function settings(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<Schemas["SettingsDocument"]> {
  const { data } = await clientOf(api).GET("/api/v1/settings/{module}", {
    params: { path: { module: "files" } },
    signal,
  });
  return data;
}

/** The account's settings, or the defaults when they cannot be read. */
export async function getSettings(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<FilesSettings> {
  try {
    const { account } = await settings(api, signal);
    return { ...DEFAULT_SETTINGS, ...account };
  } catch (error) {
    if (signal.aborted) throw error;
    return DEFAULT_SETTINGS;
  }
}

/** Whether the household's scanned PDFs are read for their printed words. */
export async function getReadScans(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<boolean> {
  const { household } = await settings(api, signal);
  return household["read_scans"] !== false;
}

export async function setReadScans(
  api: ApiAccess,
  on: boolean,
  signal: AbortSignal,
): Promise<void> {
  await clientOf(api).PATCH("/api/v1/settings/{module}/household", {
    params: { path: { module: "files" } },
    body: { read_scans: on },
    signal,
  });
}

interface Paged<T> {
  readonly items: readonly T[];
  readonly next_cursor?: string | null;
}

/** The part of a query that asks for 200 items after `cursor`. */
const from = (cursor: string | null): { limit: number; cursor?: string } => ({
  limit: 200,
  ...(cursor !== null && { cursor }),
});

/** Every page of a listing that pages by `next_cursor`. */
async function listAll<T>(
  read: (cursor: string | null) => Promise<Paged<T>>,
): Promise<T[]> {
  const items: T[] = [];
  let cursor: string | null = null;
  do {
    const page = await read(cursor);
    items.push(...page.items);
    cursor = page.next_cursor ?? null;
  } while (cursor !== null);
  return items;
}

export function listSharedWithMe(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<Share[]> {
  return listAll(async (cursor) => {
    const params = { query: { subject: "me", ...from(cursor) } };
    return (await clientOf(api).GET("/api/v1/shares", { params, signal })).data;
  });
}

/** A trashed node of a space (spec `files-trash`). */
export type TrashedNode = FileNode &
  Readonly<
    Pick<
      Schemas["FilesTrashItem"],
      | "original_path"
      | "trashed_at"
      | "trashed_by"
      | "purge_at"
      | "original_ancestor_ids"
    >
  >;

/** One page of a space's trash, what was trashed last first. */
export async function trashPage(
  api: ApiAccess,
  space: string,
  cursor: string | null,
  signal: AbortSignal,
): Promise<{ items: readonly TrashedNode[]; next_cursor: string | null }> {
  const params = { path: { id: pathId(space) }, query: from(cursor) };
  const { data } = await clientOf(api).GET("/api/files/v1/spaces/{id}/trash", {
    params,
    signal,
  });
  return { ...data, items: data.items as readonly TrashedNode[] };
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
  const params = { query: { object, limit: 5 } };
  const { data } = await clientOf(api).GET("/api/v1/activity", {
    params,
    signal,
  });
  return data.orderedItems as readonly Activity[];
}

/** Creates a file from a completed upload's blob (spec `files-content`). */
export async function createFile(
  api: ApiAccess,
  body: Schemas["FilesNewFile"],
  signal: AbortSignal,
  key?: string,
): Promise<FileNode> {
  return (await addFile(api, body, signal, key)).file;
}

/** As `createFile`; with `skip_same`, `there` says that the folder had the same file already. */
export async function addFile(
  api: ApiAccess,
  body: Schemas["FilesNewFile"],
  signal: AbortSignal,
  key?: string,
): Promise<{ readonly file: FileNode; readonly there: boolean }> {
  const params = { header: keyed(key) };
  const { data, response } = await clientOf(api).POST("/api/files/v1/files", {
    params,
    body,
    signal,
  });
  return { file: asNode(data), there: response.status === 200 };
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
  const { data } = await clientOf(api).POST("/api/files/v1/folders", {
    params: { header: keyed(guard?.key) },
    body: { parent, name, ...(guard && { private_home_only: true }) },
    signal,
  });
  return data.id;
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
  return typeof existing === "string" &&
    existing.startsWith("stube:files:folder:")
    ? existing
    : undefined;
}

/** A fresh `Idempotency-Key` value, quoted as the shell and the hosts make theirs. */
export const newKey = (): string => `"${crypto.randomUUID()}"`;

/** The header of a request that a repeat with the same `key` does not do twice. */
const keyed = (key: string | undefined): { "Idempotency-Key"?: string } =>
  key === undefined ? {} : { "Idempotency-Key": key };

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
  const params = { path: { id: pathId(id) }, header: keyed(key) };
  await clientOf(api).PATCH("/api/files/v1/nodes/{id}", {
    params,
    body: { parent },
    signal,
  });
}

/** Renames a node in place. */
export async function renameNode(
  api: ApiAccess,
  id: string,
  name: string,
  signal: AbortSignal,
): Promise<void> {
  const params = { path: { id: pathId(id) } };
  await clientOf(api).PATCH("/api/files/v1/nodes/{id}", {
    params,
    body: { name },
    signal,
  });
}

/** Moves a node to its space's trash. */
export async function trashNode(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
  key?: string,
): Promise<void> {
  const params = { path: { id: pathId(id) }, header: keyed(key) };
  await clientOf(api).DELETE("/api/files/v1/nodes/{id}", { params, signal });
}

/** Puts a trashed node back where it was, or in the main folder of its space when that is gone. */
export async function restoreNode(
  api: ApiAccess,
  id: string,
  key: string,
  signal: AbortSignal,
): Promise<{ readonly name: string; readonly parent: string | null }> {
  const params = { path: { id: pathId(id) }, header: keyed(key) };
  const { data } = await clientOf(api).POST(
    "/api/files/v1/trash/{id}/restore",
    { params, body: {}, signal },
  );
  return { name: data.name, parent: data.parent ?? null };
}

/** Copies a node into `parent`; a taken name gets a free ` (n)` suffix. */
export async function copyNode(
  api: ApiAccess,
  id: string,
  parent: string,
  signal: AbortSignal,
): Promise<void> {
  await clientOf(api).POST("/api/files/v1/nodes/{id}/copy", {
    params: { path: { id: pathId(id) } },
    body: { parent, on_conflict: "rename" },
    signal,
  });
}

/** A file's bytes; `inline` asks for a type the browser may show in place (files design D7). */
export async function fileContent(
  api: ApiAccess,
  id: string,
  inline: boolean,
  signal: AbortSignal,
): Promise<Response> {
  return send(api, fileContentPath(id, inline), {
    headers: { accept: "*/*" },
    signal,
  });
}

/** The content route of a file, as `ctx.api` takes it. */
export function fileContentPath(id: string, inline: boolean): string {
  const query = inline ? "?disposition=inline" : "";
  // eslint-disable-next-line stube/generated-client -- the answer is the file itself
  return `/api/files/v1/files/${pathId(id)}/content${query}`;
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

/** What this session can open in its built web modules, in dock order. */
export async function listOpeners(
  api: ApiAccess,
  signal: AbortSignal,
  locale: string,
): Promise<Opener[]> {
  // An app's translated name is listed under its bare language.
  const language = locale.split("-")[0]?.toLowerCase() ?? "";
  const { data } = await clientOf(api).GET("/api/v1/ui/manifest", { signal });
  return data.modules.flatMap(({ id, authorized, bundle, surface }) =>
    authorized && bundle
      ? surface.open_with.map((entry) => ({
          module: id,
          name: surface.nav?.names?.[language] ?? surface.nav?.name ?? id,
          ...entry,
        }))
      : [],
  );
}

const archivePath = (id: string): string =>
  // eslint-disable-next-line stube/generated-client -- the answer is a ZIP
  `/api/files/v1/folders/${pathId(id)}/archive`;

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

export type SavedVersion = Readonly<Schemas["SavedVersion"]>;

type Versions = Schemas["FileVersions"];

/** `items` starts with the newest. An older server leaves out all but the first two. */
export type FileVersions = Readonly<
  Pick<Versions, "content_etag" | "previous"> & Partial<Versions>
>;

export async function versions(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
  cursor?: string,
): Promise<FileVersions> {
  const params = { path: { id: pathId(id) }, query: from(cursor ?? null) };
  const { data } = await clientOf(api).GET(
    "/api/files/v1/files/{id}/versions",
    { params, signal },
  );
  return data;
}

/** What an earlier save says; null when it cannot be shown as text. */
export async function versionText(
  api: ApiAccess,
  id: string,
  version: number,
  signal: AbortSignal,
): Promise<string | null> {
  const { data } = await clientOf(api).GET(
    "/api/files/v1/files/{id}/versions/{version}/text",
    {
      params: { path: { id: pathId(id), version: String(version) } },
      signal,
    },
  );
  return data.text ?? null;
}

export async function restoreVersion(
  api: ApiAccess,
  id: string,
  version: number,
  tag: string,
  key: string,
  signal: AbortSignal,
): Promise<FileVersions> {
  const { data } = await clientOf(api).POST(
    "/api/files/v1/files/{id}/versions/{version}/restore",
    {
      params: {
        path: { id: pathId(id), version: String(version) },
        header: { "If-Match": tag, "Idempotency-Key": key },
      },
      signal,
    },
  );
  return data;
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
): Promise<FolderSyncReport & { remaining: number }> {
  const started = performance.now();
  const params = { path: { id: pathId(id) } };
  const { data, response } = await clientOf(api).GET(
    "/api/files/v1/folders/{id}/sync-report",
    { params, signal },
  );
  const report = data as FolderSyncReport;
  // HTTP Date has second precision. Charge the full trip and round conservatively.
  const serverTime = Date.parse(response.headers.get("Date") ?? "");
  const remaining =
    Date.parse(report.received_at ?? "") +
    120000 -
    serverTime -
    1000 -
    (performance.now() - started);
  return {
    ...report,
    remaining: Number.isFinite(remaining) ? Math.min(120000, remaining) : 0,
  };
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
  const params = { path: { id: pathId(folder) } };
  const { data, response } = await clientOf(api).GET(
    "/api/files/v1/folders/{id}/sync-pairings",
    { params, signal },
  );
  const items = data.items as readonly Omit<SyncPairing, "age">[];
  const now = Date.parse(response.headers.get("Date") ?? "") || Date.now();
  return items.map((item) => ({
    ...item,
    age: Math.max(0, now - Date.parse(item.received_at)),
  }));
}

/** Asks one Mac to stop on its next check; answers the state the server holds. */
export async function stopSyncPairing(
  api: ApiAccess,
  folder: string,
  pairing: string,
  key: string,
  signal: AbortSignal,
): Promise<SyncPairing["state"]> {
  const { data } = await clientOf(api).POST(
    "/api/files/v1/folders/{id}/sync-pairings/{pairing}/stop",
    {
      params: {
        path: { id: pathId(folder), pairing },
        header: { "Idempotency-Key": key },
      },
      signal,
    },
  );
  return data.state as SyncPairing["state"];
}
