import { describe, expect, it } from "vitest";
import { fromDrop, fromPicker } from "../src/picked.ts";
import { folderId } from "./fixtures.ts";
import { fileOf } from "./upload-server.ts";

const DOCS = folderId(3);

/** A dropped file as `webkitGetAsEntry` gives it. */
const fileEntry = (file: File): FileSystemFileEntry =>
  ({
    isFile: true,
    isDirectory: false,
    name: file.name,
    file: (ok: (f: File) => void) => {
      ok(file);
    },
  }) as unknown as FileSystemFileEntry;

/** A dropped folder whose reader hands out its children two at a time, as browsers batch them. */
const dirEntry = (
  name: string,
  children: readonly FileSystemEntry[],
): FileSystemDirectoryEntry =>
  ({
    isFile: false,
    isDirectory: true,
    name,
    createReader: () => {
      let at = 0;
      return {
        readEntries: (ok: (batch: FileSystemEntry[]) => void) => {
          ok(children.slice(at, at + 2));
          at += 2;
        },
      };
    },
  }) as unknown as FileSystemDirectoryEntry;

const dropOf = (entries: readonly FileSystemEntry[]): DataTransfer =>
  ({
    items: entries.map((entry) => ({
      kind: "file",
      webkitGetAsEntry: () => entry,
    })),
    files: [],
  }) as unknown as DataTransfer;

describe("picked files", () => {
  it("dropped_entries_keep_their_folders", async () => {
    const drop = dropOf([
      dirEntry("Trip", [
        fileEntry(fileOf("cover.jpg", 1)),
        dirEntry("Day 1", [
          fileEntry(fileOf("a.jpg", 1)),
          fileEntry(fileOf("b.jpg", 1)),
          fileEntry(fileOf("c.jpg", 1)),
        ]),
        dirEntry("Empty", []),
      ]),
      fileEntry(fileOf("notes.txt", 1)),
    ]);
    const { requests, folders } = await fromDrop(drop, DOCS);
    expect(folders).toEqual([["Trip", "Empty"]]);
    expect(requests.map((r) => [r.file.name, r.parent, r.path ?? []])).toEqual([
      ["cover.jpg", DOCS, ["Trip"]],
      ["a.jpg", DOCS, ["Trip", "Day 1"]],
      ["b.jpg", DOCS, ["Trip", "Day 1"]],
      ["c.jpg", DOCS, ["Trip", "Day 1"]],
      ["notes.txt", DOCS, []],
    ]);
  });

  it("picked_folder_keeps_its_relative_paths", () => {
    const { requests } = fromPicker(
      [fileOf("a.jpg", 1, "Trip/Day 1/a.jpg"), fileOf("loose.txt", 1)],
      DOCS,
    );
    expect(requests.map((r) => [r.file.name, r.path ?? []])).toEqual([
      ["a.jpg", ["Trip", "Day 1"]],
      ["loose.txt", []],
    ]);
  });

  it("unreadable_entry_spares_its_siblings", async () => {
    const broken = {
      isFile: true,
      isDirectory: false,
      name: "locked.jpg",
      file: (_: unknown, fail: (e: Error) => void) => {
        fail(new Error("NotReadableError"));
      },
    } as unknown as FileSystemEntry;
    const { requests, unreadable } = await fromDrop(
      dropOf([dirEntry("Trip", [broken, fileEntry(fileOf("ok.jpg", 1))])]),
      DOCS,
    );
    expect(requests.map((r) => r.file.name)).toEqual(["ok.jpg"]);
    expect(unreadable).toEqual(["locked.jpg"]);
  });
});
