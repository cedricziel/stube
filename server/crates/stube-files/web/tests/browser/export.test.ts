import { expect, it } from "vitest";
import { blake3Hex } from "../../src/blake3.ts";
import { exportFolder } from "../../src/export.ts";
import { exporting } from "../../src/texts/export-en.ts";
import { pathId } from "../../src/api.ts";
import {
  HOME,
  childrenPath,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
  problem,
} from "../../test/fixtures.ts";

const changes =
  "GET /api/files/v1/spaces/home/changes?since=s1&max_changes=500";
const content = (n: number) =>
  `GET /api/files/v1/files/${pathId(fileId(n))}/content`;
const denied = () => problem(404, "urn:stube:problem:not-found");
const home = node(HOME, "Home");
const phone = node(folderId(2), "Phone");

async function destination() {
  const root = await navigator.storage.getDirectory();
  return root.getDirectoryHandle(crypto.randomUUID(), { create: true });
}

async function read(dir: FileSystemDirectoryHandle, name: string) {
  return (await dir.getFileHandle(name)).getFile();
}

it("copies current documents and phone originals into separate runs", async () => {
  const parent = await destination();
  const original = await parent.getFileHandle("letter.txt", { create: true });
  const writer = await original.createWritable();
  await writer.write("old");
  await writer.close();
  const canvas = document.createElement("canvas");
  const photo = await (await fetch(canvas.toDataURL())).blob();
  const edited = new Blob(["edited"]);
  const added = new Blob(["new"]);
  const ctx = filesContext({
    api: {
      ...folder(home, [
        phone,
        node(fileId(1), "letter.txt", { blake3: await blake3Hex(edited) }),
        node(fileId(2), "new.txt", { blake3: await blake3Hex(added) }),
      ]),
      ...folder(phone, [
        node(fileId(3), "IMG.png", { blake3: await blake3Hex(photo) }),
      ]),
      [content(1)]: () => new Response(edited),
      [content(2)]: () => new Response(added),
      [content(3)]: () => new Response(photo),
      [changes]: { created: [], updated: [], destroyed: [], has_more: false },
    },
  });
  const run = () =>
    exportFolder(
      ctx.api,
      HOME,
      "home",
      parent,
      ctx.signal,
      () => undefined,
      exporting.issues,
    );
  const first = await run();
  const second = await run();
  expect(first.directory).not.toBe(second.directory);
  expect(await (await original.getFile()).text()).toBe("old");
  for (const result of [first, second]) {
    expect(result.issues).toEqual([]);
    expect(result.verified).toBe(3);
    const dir = await parent.getDirectoryHandle(result.directory);
    expect(await (await read(dir, "letter.txt")).text()).toBe("edited");
    expect(await (await read(dir, "new.txt")).text()).toBe("new");
    const saved = await read(await dir.getDirectoryHandle("Phone"), "IMG.png");
    expect(await saved.bytes()).toEqual(await photo.bytes());
    expect((await createImageBitmap(saved)).width).toBe(canvas.width);
  }
});

it("reports denied and unverified paths", async () => {
  const parent = await destination();
  const blake3 = await blake3Hex(new Blob(["right"]));
  const ctx = filesContext({
    api: {
      ...folder(home, [
        phone,
        node(fileId(1), "private", { blake3 }),
        node(fileId(2), "bad", { blake3 }),
        node(fileId(3), "mount", { origin: "external" }),
        node(fileId(4), "unknown"),
      ]),
      [childrenPath(phone.id)]: denied,
      [content(1)]: denied,
      [content(2)]: () => new Response("wrong"),
      [changes]: {
        created: ["new"],
        updated: [],
        destroyed: [],
        has_more: false,
      },
    },
  });
  const result = await exportFolder(
    ctx.api,
    HOME,
    "home",
    parent,
    ctx.signal,
    () => undefined,
    exporting.issues,
  );
  expect(result.verified).toBe(0);
  expect(result.issues).toEqual([
    "private: could not copy",
    "bad: checksum mismatch",
    "mount: external item",
    "unknown: no checksum",
    "Phone: could not list folder",
    "Space changed during export. Check for edits and export again.",
  ]);
  const dir = await parent.getDirectoryHandle(result.directory);
  await expect(read(dir, "private")).rejects.toMatchObject({
    name: "NotFoundError",
  });
});

it("keeps both files when destination names collide", async () => {
  const parent = await destination();
  const name = "a".repeat(251) + ".txt";
  const first = new Blob(["first"]);
  const second = new Blob(["second"]);
  const ctx = filesContext({
    api: {
      ...folder(home, [
        node(fileId(1), name, { blake3: await blake3Hex(first) }),
        node(fileId(2), name, { blake3: await blake3Hex(second) }),
      ]),
      [content(1)]: () => new Response(first),
      [content(2)]: () => new Response(second),
      [changes]: denied,
    },
  });
  const result = await exportFolder(
    ctx.api,
    HOME,
    "home",
    parent,
    ctx.signal,
    () => undefined,
    exporting.issues,
  );
  const dir = await parent.getDirectoryHandle(result.directory);
  expect(result.verified).toBe(2);
  expect(result.issues).toEqual([
    expect.stringContaining(name + ": name conflict, using "),
    "Could not check for changes during export.",
  ]);
  expect(await (await read(dir, name)).text()).toBe("first");
  const renamed = result.issues[0]?.split("using ")[1] ?? "";
  expect(new TextEncoder().encode(renamed).length).toBeLessThanOrEqual(255);
  expect(renamed.endsWith(".txt")).toBe(true);
  expect(await (await read(dir, renamed)).text()).toBe("second");
});
