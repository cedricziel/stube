/**
 * Files REST fixtures in the shapes the files specs describe (`files-tree`), served through
 * `createTestContext`'s API map until the server side exists.
 */
import { createTestContext, type TestContextOptions } from "@stube/sdk/testing";
import { type FileNode, type Mount, pathId } from "../src/api.ts";

export const folderId = (n: number): string =>
  `stube:files:folder:0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`;
export const fileId = (n: number): string =>
  `stube:files:file:0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`;

export const HOME = folderId(1);

export function node(
  id: string,
  name: string,
  extra: Partial<FileNode> = {},
): FileNode {
  const folder = id.startsWith("stube:files:folder:");
  return {
    id,
    kind: folder ? "folder" : "file",
    name,
    size: folder ? null : 1024,
    media_type: folder ? null : "application/octet-stream",
    modified_at: "2026-11-30T10:00:00Z",
    modified_by: "stube:core:account:00000000-0000-7000-8000-000000000001",
    version: 1,
    origin: "managed",
    blake3: null,
    available: true,
    ...extra,
  };
}

export const childrenPath = (folder: string, query = ""): string =>
  `GET /api/files/v1/folders/${pathId(folder)}/children?sort=name&order=asc&limit=200${query}`;
export const nodePath = (id: string): string =>
  `GET /api/files/v1/nodes/${pathId(id)}`;

export const pathPath = (id: string): string =>
  `GET /api/files/v1/nodes/${pathId(id)}/path`;
export const SETTINGS = "GET /api/v1/settings/files";

export const placedPath = (folder: string): string =>
  `GET /api/files/v1/folders/${pathId(folder)}/children/placed`;

/** Where children stand among `rows()`, which is their order for the asked sort. */
export const placed =
  (rows: (sort: string, order: string) => readonly FileNode[]) =>
  (request: Request): Response => {
    const query = new URL(request.url).searchParams;
    const ids = new Set(query.get("ids")?.split(","));
    const all = rows(query.get("sort") ?? "", query.get("order") ?? "");
    return Response.json({
      items: all.flatMap((row, i) =>
        ids.has(pathId(row.id))
          ? [{ ...row, previous: all[i - 1]?.id ?? null }]
          : [],
      ),
    });
  };

/** A folder's fixtures: its stat, its ancestors and one page of children. */
export function folder(
  self: FileNode,
  children: readonly FileNode[],
  ancestors: readonly FileNode[] = [],
): Record<string, unknown> {
  return {
    [nodePath(self.id)]: self,
    [pathPath(self.id)]: { items: ancestors },
    [childrenPath(self.id)]: {
      items: children,
      next_cursor: null,
      state: "s1",
    },
    [placedPath(self.id)]: placed(() => children),
  };
}

export const FAMILY = folderId(90);

export const SPACES_PATH = "GET /api/files/v1/spaces";

export const NO_CHANGES = {
  created: [],
  updated: [],
  destroyed: [],
  new_state: "s1",
  has_more: false,
};

export const HOME_CHANGES =
  "GET /api/files/v1/spaces/sp_home/changes?since=s1&max_changes=500";

export const SPACES = {
  [HOME_CHANGES]: NO_CHANGES,
  "GET /api/files/v1/spaces/sp_family/changes?since=s1&max_changes=500":
    NO_CHANGES,
  [SPACES_PATH]: {
    items: [
      { id: "sp_home", kind: "home", name: null, root: HOME, state: "s1" },
      {
        id: "sp_family",
        kind: "shared",
        name: "Family",
        root: FAMILY,
        state: "s1",
      },
    ],
  },
};

/** The first page of a folder without the rows that a `name` filter leaves out. */
function named(api: Record<string, unknown>, key: string): unknown {
  const [, name] = /&name=([^&]*)/.exec(key) ?? [];
  const page = api[key.replace(/&name=[^&]*/, "")];
  if (name === undefined || page === undefined) return undefined;
  const wanted = decodeURIComponent(name).toLowerCase();
  return async (request: Request): Promise<Response> => {
    const answer: unknown =
      typeof page === "function"
        ? await (page as (request: Request) => unknown)(request)
        : page;
    if (answer instanceof Response && !answer.ok) return answer;
    const body = (
      answer instanceof Response ? await answer.json() : answer
    ) as { items: readonly FileNode[] };
    return Response.json({
      ...body,
      items: body.items.filter((row) => row.name.toLowerCase() === wanted),
      next_cursor: null,
    });
  };
}

export function filesContext(options: Omit<TestContextOptions, "module"> = {}) {
  return createTestContext({
    module: { id: "files", version: "0.1.0" },
    ...options,
    // The ids that are asked for differ, so placing answers every query.
    api: new Proxy(options.api ?? {}, {
      get: (api, key: string) =>
        api[key] ??
        (key.includes("/children/placed?")
          ? api[key.split("?")[0] ?? ""]
          : named(api, key)),
    }),
  });
}

/** An RFC 9457 problem response; `extras` adds extension members. */
export const problem = (
  status: number,
  type: string,
  title = "Failed",
  extras: Record<string, unknown> = {},
): Response =>
  Response.json(
    { type, title, status, ...extras },
    { status, headers: { "content-type": "application/problem+json" } },
  );

/** An object as the core describes it in a share or a link (`ObjectDto` in `server/openapi.json`). */
export const objectDto = (id: string, type: string, title: string) => ({
  id,
  type,
  title,
  icon: type === "files/folder" ? "folder" : "file",
  updated_at: "2026-12-01T10:00:00Z",
  deep_link: `/app/files/${id}`,
});

/** One share as `GET /api/v1/shares` lists it (`ShareItem`). */
export const shareItem = (fields: {
  id: string;
  object: ReturnType<typeof objectDto>;
  subject: string;
  role: string;
  created_by: string | null;
  audience?: "members" | "everyone";
}) => ({
  expires_at: null,
  created_at: "2026-12-01T10:00:00Z",
  ...fields,
});

/** One link as `GET /api/v1/share-links` lists it (`LinkItem`). */
export const linkItem = (fields: {
  id: string;
  object: ReturnType<typeof objectDto>;
  role: string;
  expires_at: string;
  created_by: string | null;
}) => ({
  has_password: false,
  created_at: "2026-12-01T10:00:00Z",
  ...fields,
});

export const SEARCH = "/api/files/v1/search";
/** The request key of a search, in the order the client writes its parameters. */
export const searchKey = (params: Record<string, string>): string =>
  `GET ${SEARCH}?${new URLSearchParams(params).toString()}`;

/** A search hit as the Files route answers it. */
export const searchHit = (id: string, title: string, snippet = "") => ({
  id,
  type: id.startsWith("stube:files:folder:") ? "files/folder" : "files/file",
  title,
  subtitle: "Home",
  icon: "file",
  mime: id.startsWith("stube:files:folder:") ? null : "text/plain",
  updated_at: "2026-12-01T10:00:00Z",
  deep_link: `/files/file/${id}`,
  web_url: null,
  snippet,
  score: 1,
});
export const page = (items: unknown[], next_cursor: string | null = null) => ({
  items,
  next_cursor,
  truncated: false,
});

/** An attached folder as `GET /api/files/v1/mounts` lists it: ready and scanned. */
export const mountItem = (
  fields: Partial<Mount> & Pick<Mount, "folder">,
): Mount => ({
  id: "stube:files:mount:0190aa00-0000-7000-8000-000000000020",
  config_id: "media",
  state: "ready",
  held_removals: null,
  root_changed: false,
  last_scan_at: "2026-12-02T10:00:00Z",
  problem: null,
  entries: 1204,
  last_scan: null,
  background_reading: true,
  ...fields,
});

/** The rows the server lists in `sort` and `order`, folders first, as its name order puts them. */
const ordered = (
  rows: readonly FileNode[],
  sort: string,
  order: string,
): FileNode[] => {
  const value = (row: FileNode): string | number =>
    sort === "size"
      ? (row.size ?? 0)
      : sort === "modified"
        ? row.modified_at
        : row.name.toLowerCase();
  const sign = order === "asc" ? 1 : -1;
  return [...rows].sort((a, b) => {
    if (a.kind !== b.kind) return a.kind === "folder" ? -1 : 1;
    const [x, y] = [value(a), value(b)];
    return sign * (x < y ? -1 : x > y ? 1 : a.id < b.id ? -1 : 1);
  });
};

/** A folder of any length, listed 200 rows a page in every order as the server does. */
export function longFolder(
  self: FileNode,
  rows: () => readonly FileNode[],
  ancestors: readonly FileNode[] = [],
): Record<string, unknown> {
  const api: Record<string, unknown> = {
    ...folder(self, [], ancestors),
    [placedPath(self.id)]: placed((sort, order) =>
      ordered(rows(), sort, order),
    ),
  };
  const base = childrenPath(self.id).split("?")[0] ?? "";
  for (const sort of ["name", "modified", "size"])
    for (const order of ["asc", "desc"])
      for (let from = 0; from === 0 || from < rows().length; from += 200) {
        const cursor = from === 0 ? "" : `&cursor=c${String(from)}`;
        api[`${base}?sort=${sort}&order=${order}&limit=200${cursor}`] = () => {
          const all = ordered(rows(), sort, order);
          const to = from + 200;
          return Response.json({
            items: all.slice(from, to),
            next_cursor: to < all.length ? `c${String(to)}` : null,
            state: "s1",
          });
        };
      }
  return api;
}
