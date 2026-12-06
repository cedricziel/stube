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

async function get<T>(
  api: ApiAccess,
  path: string,
  signal?: AbortSignal,
): Promise<T> {
  const init: RequestInit = { headers: { accept: "application/json" } };
  if (signal) init.signal = signal;
  const response = await api.fetch(`${BASE}${path}`, init);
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

const id = encodeURIComponent;

export class FilesApi {
  readonly #api: ApiAccess;
  readonly #signal: AbortSignal | undefined;

  constructor(api: ApiAccess, signal?: AbortSignal) {
    this.#api = api;
    this.#signal = signal;
  }

  async spaces(): Promise<readonly Space[]> {
    const { items } = await get<{ items: readonly Space[] }>(
      this.#api,
      "/spaces",
      this.#signal,
    );
    return items;
  }

  node(nodeId: string): Promise<FileNode> {
    return get(this.#api, `/nodes/${id(nodeId)}`, this.#signal);
  }

  /** One page of a folder's children, folders first, by name. */
  children(folder: string, cursor: string | null = null): Promise<Page<FileNode>> {
    const query = `?sort=name&order=asc&limit=200${cursor === null ? "" : `&cursor=${id(cursor)}`}`;
    return get(
      this.#api,
      `/folders/${id(folder)}/children${query}`,
      this.#signal,
    );
  }
}
