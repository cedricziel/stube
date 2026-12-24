import type { ApiAccess } from "@stube/sdk";
import { describe, expect, it } from "vitest";
import {
  copyNode,
  fileContent,
  folderArchive,
  getChanges,
  getNode,
  getPath,
  listChildren,
  listTrash,
  moveNode,
  renameNode,
  scanMount,
  trashNode,
} from "../src/api.ts";

const UUID = "0190aa00-0000-7000-8000-000000000001";
const FOLDER = `stube:files:folder:${UUID}`;
const FILE = `stube:files:file:${UUID}`;
const MOUNT = `stube:files:mount:${UUID}`;

/** Answers every request with an empty page and records its path. */
function recorder(): { api: ApiAccess; paths: string[] } {
  const paths: string[] = [];
  return {
    paths,
    api: {
      mediaUrl: (path) => `https://stube.test${path}`,
      fetch: (path) => {
        paths.push(path);
        return Promise.resolve(
          Response.json({ items: [], next_cursor: null, state: "s1" }),
        );
      },
    },
  };
}

describe("REST paths", () => {
  it("listing_a_global_folder_id_requests_the_bare_uuid_path", async () => {
    const { api, paths } = recorder();

    await listChildren(api, FOLDER, new AbortController().signal);

    expect(paths).toEqual([
      `/api/files/v1/folders/${UUID}/children?sort=name&order=asc&limit=200`,
    ]);
  });

  it("a_path_takes_a_bare_uuid_except_for_a_mount", async () => {
    const signal = new AbortController().signal;
    const calls: readonly [string, (api: ApiAccess) => Promise<unknown>, string][] = [
      [
        "getNode",
        (api) => getNode(api, FOLDER, signal),
        `/api/files/v1/nodes/${UUID}`,
      ],
      [
        "listChildren",
        (api) => listChildren(api, FOLDER, signal),
        `/api/files/v1/folders/${UUID}/children?sort=name&order=asc&limit=200`,
      ],
      [
        "getChanges",
        (api) => getChanges(api, FOLDER, "s1", signal),
        `/api/files/v1/spaces/${UUID}/changes?since=s1&max_changes=500`,
      ],
      [
        "scanMount",
        (api) => scanMount(api, MOUNT, { accept_new_root: true }, signal),
        `/api/files/v1/mounts/${MOUNT}/scan`,
      ],
      [
        "getPath",
        (api) => getPath(api, FOLDER, signal),
        `/api/files/v1/nodes/${UUID}/path`,
      ],
      [
        "listTrash",
        (api) => listTrash(api, FOLDER, signal),
        `/api/files/v1/spaces/${UUID}/trash?limit=200`,
      ],
      [
        "moveNode",
        (api) => moveNode(api, FILE, FOLDER, signal),
        `/api/files/v1/nodes/${UUID}`,
      ],
      [
        "renameNode",
        (api) => renameNode(api, FILE, "renamed.txt", signal),
        `/api/files/v1/nodes/${UUID}`,
      ],
      [
        "trashNode",
        (api) => trashNode(api, FILE, signal),
        `/api/files/v1/nodes/${UUID}`,
      ],
      [
        "copyNode",
        (api) => copyNode(api, FILE, FOLDER, signal),
        `/api/files/v1/nodes/${UUID}/copy`,
      ],
      [
        "fileContent",
        (api) => fileContent(api, FILE, true, signal),
        `/api/files/v1/files/${UUID}/content?disposition=inline`,
      ],
      [
        "folderArchive",
        (api) => folderArchive(api, FOLDER, signal),
        `/api/files/v1/folders/${UUID}/archive`,
      ],
    ];

    for (const [name, run, expected] of calls) {
      const { api, paths } = recorder();
      await run(api);
      expect(paths, name).toEqual([expected]);
    }
  });
});
