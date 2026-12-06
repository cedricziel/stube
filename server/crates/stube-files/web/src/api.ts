/**
 * Files REST calls (files design D21, spec `files-tree`), through the window's `ctx.api.fetch`.
 * Hand-typed from the specs until the generated client covers `/api/files/v1`.
 */
import { type ApiAccess, ProblemError } from "@stube/sdk";

export interface Space {
  readonly id: string;
  readonly kind: "home" | "shared";
  /** Null for a home space; clients show "Home". */
  readonly name: string | null;
  /** The space's root folder. */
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
  /** False for an entry of an unavailable mount. */
  readonly available: boolean;
}

export interface Page<T> {
  readonly items: readonly T[];
  readonly next_cursor: string | null;
  /** The space's change state when the page was read. */
  readonly state: string;
}

const BASE = "/api/files/v1";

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
): Promise<Response> {
  return send(api, path, {
    method: "POST",
    headers: { "content-type": "application/json" },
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
  return get(api, `${BASE}/nodes/${encodeURIComponent(id)}`, signal);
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
  const items: FileNode[] = [];
  let state = "";
  let cursor: string | null = null;
  do {
    const after = cursor === null ? "" : `&cursor=${encodeURIComponent(cursor)}`;
    const page: Page<FileNode> = await get(
      api,
      `${BASE}/folders/${encodeURIComponent(folder)}/children?sort=name&order=asc&limit=200${after}`,
      signal,
    );
    items.push(...page.items);
    if (cursor === null) state = page.state;
    cursor = page.next_cursor;
  } while (cursor !== null);
  return { items, state };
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
    `${BASE}/spaces/${encodeURIComponent(space)}/changes?since=${encodeURIComponent(since)}&max_changes=500`,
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
  await post(api, `${BASE}/mounts/${encodeURIComponent(mount)}/scan`, body, signal);
}

/** The node's ancestors, from the highest one the caller can view down to its parent. */
export async function getPath(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
): Promise<readonly FileNode[]> {
  const { items } = await get<{ items: readonly FileNode[] }>(
    api,
    `${BASE}/nodes/${encodeURIComponent(id)}/path`,
    signal,
  );
  return items;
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
