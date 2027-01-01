import {
  BlobReader,
  BlobWriter,
  ZipWriter,
  type ZipWriterAddDataOptions,
} from "@zip.js/zip.js/index-native.js";
import { expect, it } from "vitest";
import { readSelection } from "../../src/library-source.ts";

const signal = new AbortController().signal;

async function zip(
  name: string,
  entries: Readonly<Record<string, string>>,
  options: ZipWriterAddDataOptions = {},
): Promise<File> {
  const writer = new ZipWriter(new BlobWriter(), { useWebWorkers: false });
  for (const [path, text] of Object.entries(entries))
    await writer.add(path, new BlobReader(new Blob([text])), options);
  return new File([await writer.close()], name);
}

it("merges_parts", async () => {
  const { sources, refused } = await readSelection(
    [
      await zip("a-001.zip", { "Export/Holiday/a.jpg": "picture" }),
      await zip("a-002.zip", { "Export/Holiday/a.jpg.json": "{}" }),
    ],
    signal,
  );
  expect(refused).toEqual([]);
  expect(sources.map((s) => s.path)).toEqual([
    "Export/Holiday/a.jpg",
    "Export/Holiday/a.jpg.json",
  ]);
  expect(sources.map((s) => s.part)).toEqual([1, 2]);
  expect(await (await sources[0]?.open(signal))?.text()).toBe("picture");
});

it("refuses_unsafe_paths", async () => {
  const { sources, refused } = await readSelection(
    [
      await zip("a.zip", {
        "../../secret.jpg": "x",
        "/root.jpg": "x",
        "A\\b.jpg": "x",
        "A//b.jpg": "x",
        "A/ok.jpg": "x",
      }),
      await zip("link.zip", { "A/link.jpg": "x" }, { unixMode: 0o120777 }),
      await zip("locked.zip", { "A/locked.jpg": "x" }, { password: "p" }),
    ],
    signal,
  );
  expect(sources.map((s) => s.path)).toEqual(["A/ok.jpg"]);
  expect(refused.map((r) => r.reason)).toEqual([
    "Unsafe path",
    "Unsafe path",
    "Unsafe path",
    "Unsafe path",
    "Not a regular file",
    "Encrypted",
  ]);
});

it("refuses_a_bomb", async () => {
  const { sources, refused } = await readSelection(
    [await zip("a.zip", { "A/zeros.jpg": "0".repeat(8 * 1024 * 1024) })],
    signal,
  );
  expect(sources).toEqual([]);
  expect(refused[0]?.reason).toBe("Unpacks to far more than its size");
});

it("stops_at_the_claimed_size", async () => {
  const honest = await zip("a.zip", { "A/a.jpg": "0123456789".repeat(100) });
  const bytes = new Uint8Array(await honest.arrayBuffer());
  const view = new DataView(bytes.buffer);
  // The size in the central directory (signature PK\1\2, at 24) now says 10 bytes.
  for (let at = 0; at < bytes.length - 4; at += 1)
    if (view.getUint32(at, true) === 0x02014b50)
      view.setUint32(at + 24, 10, true);
  const { sources } = await readSelection([new File([bytes], "a.zip")], signal);
  expect(sources[0]?.size).toBe(10);
  await expect(sources[0]?.open(signal)).rejects.toThrow();
});

it("names_a_broken_zip", async () => {
  const { sources, refused, unreadable } = await readSelection(
    [
      new File(["no zip"], "part-2.zip"),
      await zip("a.zip", { "A/a.jpg": "x" }),
    ],
    signal,
  );
  expect(sources).toHaveLength(1);
  expect(refused).toEqual([
    { path: "part-2.zip", reason: "This ZIP could not be read" },
  ]);
  expect(unreadable).toEqual(["part-2.zip"]);
});
