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

/** A problem for a failure that has no problem body, such as a lost connection. */
export function toProblem(error: unknown): ProblemError {
  return error instanceof ProblemError
    ? error
    : new ProblemError(
        {
          type: "about:blank",
          title: "Files could not be loaded",
          detail: "Check your connection and try again.",
        },
        new Response(null, { status: 503 }),
      );
}

async function get<T>(
  api: ApiAccess,
  path: string,
  signal: AbortSignal,
): Promise<T> {
  const response = await api.fetch(`${BASE}${path}`, {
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
    "/spaces",
    signal,
  );
  return items;
}

export function getNode(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
): Promise<FileNode> {
  return get(api, `/nodes/${encodeURIComponent(id)}`, signal);
}

/** One page of a folder's children, folders first, by name. */
export function listChildren(
  api: ApiAccess,
  folder: string,
  signal: AbortSignal,
  cursor: string | null = null,
): Promise<Page<FileNode>> {
  const after = cursor === null ? "" : `&cursor=${encodeURIComponent(cursor)}`;
  return get(
    api,
    `/folders/${encodeURIComponent(folder)}/children?sort=name&order=asc&limit=200${after}`,
    signal,
  );
}
