import { blake3Hex } from "@stube/upload";
import { beforeEach, describe, expect, it } from "vitest";
import { LibraryImport } from "../src/library-import.ts";
import { json, libraryServer, picked } from "./library-server.ts";
import { HOUSEHOLD } from "./upload-fake.ts";

const YEAR = "Export/Photos from 2019";
const ALBUM = "Export/Holiday";

const library = (): File[] => [
  picked(`${YEAR}/a.jpg`, "A"),
  picked(`${YEAR}/a.jpg.json`, json()),
  picked(`${YEAR}/b.jpg`, "B"),
  picked(`${ALBUM}/metadata.json`, JSON.stringify({ title: "Holiday" })),
  picked(`${ALBUM}/a.jpg`, "A"),
  picked(`${ALBUM}/c.mp4`, "C"),
];

let server: ReturnType<typeof libraryServer>;
let clock = 0;
beforeEach(() => {
  server = libraryServer();
});

function importer(): LibraryImport {
  const made = new LibraryImport({
    hash: () => Promise.resolve(null),
    now: () => clock,
    pause: (ms, signal) => {
      clock += ms;
      signal.throwIfAborted();
      return Promise.resolve();
    },
  });
  made.attach({
    api: server.api,
    household: HOUSEHOLD,
    progress: () => undefined,
  });
  return made;
}

async function ready(files = library()): Promise<LibraryImport> {
  const made = importer();
  await made.choose(files);
  expect(made.view.reason).toBeNull();
  expect(made.view.phase).toBe("ready");
  return made;
}

describe("preview", () => {
  it("preview_counts_what_is_known", async () => {
    server.state.library.set(await blake3Hex(new Blob(["B"])), "asset");
    const made = await ready();
    expect(made.view.summary).toMatchObject({
      photos: 3,
      videos: 1,
      known: 1,
      copies: 1,
      fresh: 2,
      entries: 6,
    });
    expect(made.view.summary?.albums).toEqual([{ title: "Holiday", count: 2, existing: false, note: null }]);
    expect(made.view.summary?.attention.map((a) => a.path)).toEqual([`${ALBUM}/c.mp4`, `${YEAR}/b.jpg`]);
    expect(server.nodes).toEqual([]);
  });

  it("nothing_to_import_is_said", async () => {
    const made = importer();
    await made.choose([picked("A/readme.txt")]);
    expect(made.view).toMatchObject({
      phase: "choose",
      reason: "There are no photos or videos in this selection.",
    });
  });
});
