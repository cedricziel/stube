/**
 * Files REST calls (files design D21, spec `files-tree`), through the window's `ctx.api.fetch`.
 * Hand-typed from the specs until the generated client covers `/api/files/v1`.
 */
import { type ApiAccess, ProblemError } from "@stube/sdk";

export interface Space {
  readonly id: string;
  readonly kind: "home" | "shared" | "orphaned";
  /** Null for a home space; clients show "Home". */
  readonly name: string | null;
  /** The space's root folder, a global id `stube:files:folder:<uuid>`. */
  readonly root: string;
  readonly state: string;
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
  readonly origin: "managed" | "external";
  readonly blake3: string | null;
  /** False for entries of an unavailable mount; absent on path ancestors. */
  readonly available?: boolean;
}

export interface Page<T> extends Paged<T> {
  /** The space's change state when the page was read. */
  readonly state: string;
}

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

async function send(
  api: ApiAccess,
  path: string,
  init: Omit<RequestInit, "headers"> & {
    readonly headers?: Readonly<Record<string, string>>;
  },
): Promise<Response> {
  const response = await api.fetch(path, {
    ...init,
    headers: { accept: "application/json", ...init.headers },
  });
  if (!response.ok)
    throw (
      (await ProblemError.fromResponse(response)) ??
      new ProblemError(
        {
          type: "about:blank",
          title: `The server answered ${String(response.status)}`,
        },
        response,
      )
    );
  return response;
}

async function get<T>(
  api: ApiAccess,
  path: string,
  signal: AbortSignal,
): Promise<T> {
  return (await (await send(api, path, { signal })).json()) as T;
}

async function post(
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

/**
 * Every child of a folder, folders first, by name, following the cursor to the last page, with
 * the space's change state when the first page was read.
 */
export async function listChildren(
  api: ApiAccess,
  folder: string,
  signal: AbortSignal,
): Promise<{ items: FileNode[]; state: string }> {
  const { items, first } = await listAll<Page<FileNode>>(
    api,
    `${BASE}/folders/${pathId(folder)}/children?sort=name&order=asc`,
    signal,
  );
  return { items, state: first.state };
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
  /** The folder that represents the mount. */
  readonly folder: string;
  readonly state: "scanning" | "ready" | "unavailable" | "removal_held" | "detaching";
  /** Removals a scan holds back until an admin confirms this exact count. */
  readonly held_removals: number | null;
  /** The root came back as another disk; a scan waits for an admin to accept it. */
  readonly root_changed: boolean;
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

/** Starts a scan that accepts a changed root or applies the held removals. */
export async function scanMount(
  api: ApiAccess,
  mount: string,
  body: { accept_new_root: true } | { confirm_removals: number },
  signal: AbortSignal,
): Promise<void> {
  await post(api, `${BASE}/mounts/${pathId(mount)}/scan`, body, signal);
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

interface Paged<T> {
  readonly items: readonly T[];
  readonly next_cursor: string | null;
}

/** Every page of a listing that pages by `next_cursor`, 200 at a time, and its first page. */
async function listAll<P extends Paged<unknown>>(
  api: ApiAccess,
  path: string,
  signal: AbortSignal,
): Promise<{ items: P["items"][number][]; first: P }> {
  const join = path.includes("?") ? "&" : "?";
  const read = (cursor: string | null): Promise<P> =>
    get(
      api,
      `${path}${join}limit=200${cursor === null ? "" : `&cursor=${encodeURIComponent(cursor)}`}`,
      signal,
    );
  const first = await read(null);
  const items = [...first.items];
  for (let cursor = first.next_cursor; cursor !== null; ) {
    const page = await read(cursor);
    items.push(...page.items);
    cursor = page.next_cursor;
  }
  return { items, first };
}

/** The object a share or a link is about, as the core describes it (`ObjectDto`). */
export interface SharedObject {
  /** The object's global id, of any module. */
  readonly id: string;
  /** Its object type, such as `files/folder`. */
  readonly type: string;
  readonly title: string;
  readonly icon: string;
  readonly updated_at: string;
  /** The client route that opens it. */
  readonly deep_link: string;
}

/** A share naming the caller, a group of theirs or their household (spec `sharing`). */
export interface Share {
  readonly id: string;
  /** The shared object; `object.id` is its global id. */
  readonly object: SharedObject;
  /** An account, group or household audience (authorization spec `sharing`). */
  readonly subject?: string;
  /** For a household subject: `members` leaves guests out, `everyone` includes them. */
  readonly audience?: "members" | "everyone";
  readonly role: string;
  readonly expires_at: string | null;
  readonly created_at: string;
  /** The sharer's account id; null for the system. */
  readonly created_by: string | null;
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

export function listTrash(
  api: ApiAccess,
  space: string,
  signal: AbortSignal,
): Promise<TrashedNode[]> {
  return listAll<Paged<TrashedNode>>(
    api,
    `${BASE}/spaces/${pathId(space)}/trash`,
    signal,
  ).then(({ items }) => items);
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
    readonly modified_at?: string;
  },
  signal: AbortSignal,
  key?: string,
): Promise<void> {
  await post(
    api,
    `${BASE}/files`,
    body,
    signal,
    "POST",
    key ? { "Idempotency-Key": key } : {},
  );
}

const NAME_CONFLICT = "urn:stube:problem:files:name-conflict";

/** Creates the folder `name` in `parent`; answers its id. A taken name is a `name-conflict`. */
export async function createFolder(
  api: ApiAccess,
  parent: string,
  name: string,
  signal: AbortSignal,
): Promise<string> {
  const response = await post(api, `${BASE}/folders`, { parent, name }, signal);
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
    // A conflict names the existing sibling's global id (spec `files-tree`), a file or a folder.
    const existing: unknown =
      error instanceof ProblemError && error.type === NAME_CONFLICT
        ? error.extensions["existing"]
        : undefined;
    // A file of that name blocks the folder.
    if (typeof existing === "string" && existing.startsWith("stube:files:folder:"))
      return existing;
    throw error;
  }
}

/** Creates a resumable upload of `length` bytes (spec `resumable-uploads`); answers its URL. */
export async function createUpload(
  api: ApiAccess,
  length: number,
  blake3: string | null,
  signal: AbortSignal,
): Promise<string> {
  const response = await send(api, "/api/v1/uploads", {
    method: "POST",
    headers: {
      "upload-complete": "?0",
      "upload-length": String(length),
      ...(blake3 ? { "stube-blake3": blake3 } : {}),
    },
    signal,
  });
  const location = response.headers.get("location");
  if (!location) throw new Error("the upload has no location");
  return location;
}

/** Appends `chunk` at `offset`; answers the new offset, or the blob's BLAKE3 once complete. */
export async function appendUpload(
  api: ApiAccess,
  location: string,
  offset: number,
  chunk: Blob,
  last: boolean,
  signal: AbortSignal,
): Promise<{ offset: number } | { blake3: string }> {
  const response = await send(api, location, {
    method: "PATCH",
    headers: {
      "content-type": "application/partial-upload",
      "upload-offset": String(offset),
      "upload-complete": last ? "?1" : "?0",
    },
    body: chunk,
    signal,
  });
  if (last && response.status === 201)
    return { blake3: ((await response.json()) as { blake3: string }).blake3 };
  return {
    offset: Number(
      response.headers.get("upload-offset") ?? offset + chunk.size,
    ),
  };
}

/** The bytes the server holds of an upload. */
export async function uploadOffset(
  api: ApiAccess,
  location: string,
  signal: AbortSignal,
): Promise<number> {
  const response = await send(api, location, { method: "HEAD", signal });
  return Number(response.headers.get("upload-offset") ?? 0);
}

export async function deleteUpload(
  api: ApiAccess,
  location: string,
): Promise<void> {
  await send(api, location, { method: "DELETE" });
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

/** Same-origin URL for a native image, audio or video element. */
export function fileContentUrl(
  api: ApiAccess,
  id: string,
  inline: boolean,
): string {
  const query = inline ? "?disposition=inline" : "";
  return api.mediaUrl(`${BASE}/files/${pathId(id)}/content${query}`);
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

/** Whether the caller holds `permission` on `object` (authorization `POST /api/v1/authz/check`). */
export async function allowed(
  api: ApiAccess,
  permission: string,
  object: string,
  signal: AbortSignal,
): Promise<boolean> {
  const response = await post(
    api,
    "/api/v1/authz/check",
    { permission, object },
    signal,
  );
  return ((await response.json()) as { allowed: boolean }).allowed;
}

/** A share link as listed; the token is never listed again after creation. */
export interface ShareLink {
  readonly id: string;
  /** The object the link opens. */
  readonly object: SharedObject;
  readonly role: string;
  readonly expires_at: string | null;
  readonly has_password: boolean;
  readonly created_by: string | null;
}

/** An object's shares, needing `share` on it. */
export const objectShares = (
  api: ApiAccess,
  object: string,
  signal: AbortSignal,
): Promise<Share[]> => itemsAbout<Share>(api, "/api/v1/shares", object, signal);

/** An object's live share links, needing `share` on it. */
export const objectLinks = (
  api: ApiAccess,
  object: string,
  signal: AbortSignal,
): Promise<ShareLink[]> =>
  itemsAbout<ShareLink>(api, "/api/v1/share-links", object, signal);

async function itemsAbout<T>(
  api: ApiAccess,
  path: string,
  object: string,
  signal: AbortSignal,
): Promise<T[]> {
  const query = `object=${encodeURIComponent(object)}`;
  return (await listAll<Paged<T>>(api, `${path}?${query}`, signal)).items;
}

/** Creates a link; its `url` carries the token, which no later answer shows again. */
export async function createLink(
  api: ApiAccess,
  object: string,
  role: string,
  expiresAt: string,
  signal: AbortSignal,
): Promise<ShareLink & { readonly url: string }> {
  const response = await post(
    api,
    "/api/v1/share-links",
    { object, role, expires_at: expiresAt },
    signal,
  );
  return (await response.json()) as ShareLink & { url: string };
}

/** Removes a share (`/api/v1/shares/{id}`) or revokes a link (`/api/v1/share-links/{id}`). */
export async function unshare(
  api: ApiAccess,
  kind: "shares" | "share-links",
  id: string,
  signal: AbortSignal,
): Promise<void> {
  await send(api, `/api/v1/${kind}/${pathId(id)}`, {
    method: "DELETE",
    signal,
  });
}

/** A member of the household (identity `GET /api/v1/household/members`). */
export interface Member {
  readonly id: string;
  readonly display_name: string;
  readonly role: string;
}

export async function listMembers(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<Member[]> {
  return (
    await listAll<Paged<Member>>(api, "/api/v1/household/members", signal)
  ).items;
}

/** Grants `role` on `object` to `subject`. */
export async function share(
  api: ApiAccess,
  object: string,
  subject: string,
  role: string,
  signal: AbortSignal,
): Promise<void> {
  await post(api, "/api/v1/shares", { object, subject, role }, signal);
}

/** A folder's visible subtree as one ZIP (files design D7). */
export function folderArchive(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
): Promise<Response> {
  return send(api, `${BASE}/folders/${pathId(id)}/archive`, {
    headers: { accept: "application/zip" },
    signal,
  });
}
