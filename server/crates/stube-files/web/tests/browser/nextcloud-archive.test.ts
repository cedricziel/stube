import { BlobReader, BlobWriter, ZipWriter } from "@zip.js/zip.js/index-native.js";
import { expect, it } from "vitest";
import { cdp } from "vitest/browser";
import { archiveFolder } from "../../src/nextcloud-archive.ts";
import { inspect } from "../../src/nextcloud.ts";

async function archive(names: string[], symlink = false) {
  const zip = new ZipWriter(new BlobWriter(), { useWebWorkers: false });
  for (const name of names)
    await zip.add(name, new BlobReader(new Blob([name.endsWith("/") ? "" : "abc"])), {
      directory: name.endsWith("/"),
      ...(symlink ? { unixMode: 0o120777 } : {}),
    });
  return new File([await zip.close()], "Holiday.zip");
}

const signal = new AbortController().signal;
it("includes empty folders and counts local bytes", async () => {
  const root = await archiveFolder(await archive(["Holiday/a.txt", "Holiday/Empty/"]), signal);
  expect(await inspect(root, signal)).toMatchObject({
    name: "Holiday",
    folders: 2,
    files: 1,
    bytes: 3,
    gaps: [],
  });
});

it.each([
  ["Holiday/a", "Other/b"],
  ["Holiday/../escape"],
  ["Holiday/file", "Holiday/file/nested"],
  ["Holiday//file"],
  ["Holiday\\file"],
  ["file.txt"],
])("unsafe archive sends nothing (%s)", async (...names) => {
  const source = await archive(names);
  await expect(archiveFolder(source, signal)).rejects.toThrow();
});
it.each([
  // Nextcloud stores only the DOS time, in UTC.
  ["DOS time alone", false],
  ["an extended timestamp", true],
])("keeps the modified time away from UTC (%s)", async (_, extendedTimestamp) => {
  const modified = Date.UTC(2025, 4, 6, 15, 6, 20);
  const session = cdp() as unknown as {
    send: (method: string, params: object) => Promise<unknown>;
  };
  await session.send("Emulation.setTimezoneOverride", { timezoneId: "Europe/Berlin" });
  try {
    const zip = new ZipWriter(new BlobWriter(), { useWebWorkers: false });
    // zip.js writes the DOS time from local fields, so hand it UTC ones.
    const utc = new Date(modified);
    const lastModDate = extendedTimestamp
      ? utc
      : new Date(2025, 4, 6, utc.getUTCHours(), utc.getUTCMinutes(), utc.getUTCSeconds());
    await zip.add("Holiday/a.txt", new BlobReader(new Blob(["abc"])), {
      extendedTimestamp,
      lastModDate,
    });
    const root = await archiveFolder(new File([await zip.close()], "Holiday.zip"), signal);
    const preview = await inspect(root, signal);
    expect(preview.entries.find((entry) => entry.file)?.file?.lastModified).toBe(modified);
  } finally {
    await session.send("Emulation.setTimezoneOverride", { timezoneId: "" });
  }
});
it("refuses symlinks", async () => {
  await expect(archiveFolder(await archive(["Holiday/link"], true), signal)).rejects.toThrow();
});
it("bounds implied folders as well as ZIP records", async () => {
  const files = Array.from(
    { length: 40 },
    (_, i) => "Holiday/" + String(i) + "/" + "sub/".repeat(25) + "one",
  );
  const source = await archive(files);
  await expect(archiveFolder(source, signal)).rejects.toThrow();
});
