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

async function get<T>(
  api: ApiAccess,
  path: string,
  signal: AbortSignal,
): Promise<T> {
  const response = await api.fetch(path, {
    headers: { accept: "application/json" },
    signal,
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
  return (await response.json()) as T;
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

/** Every child of a folder, folders first, by name, following the cursor to the last page. */
export async function listChildren(
  api: ApiAccess,
  folder: string,
  signal: AbortSignal,
): Promise<FileNode[]> {
  const items: FileNode[] = [];
  let cursor: string | null = null;
  do {
    const after = cursor === null ? "" : `&cursor=${encodeURIComponent(cursor)}`;
    const page: Page<FileNode> = await get(
      api,
      `${BASE}/folders/${encodeURIComponent(folder)}/children?sort=name&order=asc&limit=200${after}`,
      signal,
    );
    items.push(...page.items);
    cursor = page.next_cursor;
  } while (cursor !== null);
  return items;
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
