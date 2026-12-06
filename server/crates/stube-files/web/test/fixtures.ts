/**
 * Files REST fixtures in the shapes the files specs describe (`files-tree`), served through
 * `createTestContext`'s API map until the server side exists.
 */
import { createTestContext, type TestContextOptions } from "@stube/sdk/testing";
import type { FileNode } from "../src/api.ts";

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
  `GET /api/files/v1/folders/${encodeURIComponent(folder)}/children?sort=name&order=asc&limit=200${query}`;
export const nodePath = (id: string): string =>
  `GET /api/files/v1/nodes/${encodeURIComponent(id)}`;

export const pathPath = (id: string): string =>
  `GET /api/files/v1/nodes/${encodeURIComponent(id)}/path`;
export const SETTINGS = "GET /api/v1/settings/files";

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
  };
}

export const FAMILY = folderId(90);

export const SPACES_PATH = "GET /api/files/v1/spaces";

export const SPACES = {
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

export function filesContext(options: Omit<TestContextOptions, "module"> = {}) {
  return createTestContext({
    module: { id: "files", version: "0.1.0" },
    ...options,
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
