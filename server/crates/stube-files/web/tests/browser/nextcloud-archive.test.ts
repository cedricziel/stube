import {
  BlobReader,
  BlobWriter,
  ZipWriter,
} from "@zip.js/zip.js/index-native.js";
import { expect, it } from "vitest";
import { cdp } from "vitest/browser";
import {
  ArchiveError,
  type ArchiveRefusal,
  archiveFolder,
  archiveRefusal,
} from "../../src/nextcloud-archive.ts";
import { inspect } from "../../src/nextcloud.ts";

async function archive(
  names: string[],
  options: { symlink?: boolean; password?: string } = {},
) {
  const zip = new ZipWriter(new BlobWriter(), { useWebWorkers: false });
  for (const name of names)
    await zip.add(
      name,
      new BlobReader(new Blob([name.endsWith("/") ? "" : "abc"])),
      {
        directory: name.endsWith("/"),
        ...(options.password ? { password: options.password } : {}),
        ...(options.symlink ? { unixMode: 0o120777 } : {}),
      },
    );
  return new File([await zip.close()], "Holiday.zip");
}

const signal = new AbortController().signal;

function replaceAll(bytes: Uint8Array, from: string, to: string) {
  const lookup = new TextEncoder().encode(from);
  const replacement = new TextEncoder().encode(to);
  const patched = bytes.slice();
  for (let i = 0; i <= patched.length - lookup.length; i += 1) {
    if (lookup.every((byte, offset) => patched[i + offset] === byte))
      patched.set(replacement, i);
  }
  return patched;
}

async function refusalOf(work: Promise<unknown>): Promise<ArchiveRefusal> {
  try {
    await work;
  } catch (error) {
    expect(error).toBeInstanceOf(ArchiveError);
    return (error as ArchiveError).refusal;
  }
  throw new Error("Expected an archive refusal");
}

it("includes empty folders and counts local bytes", async () => {
  const root = await archiveFolder(
    await archive(["Holiday/a.txt", "Holiday/Empty/"]),
    signal,
  );
  expect(await inspect(root, signal)).toMatchObject({
    name: "Holiday",
    folders: 2,
    files: 1,
    bytes: 3,
    gaps: [],
  });
});

it.each([
  [["Holiday/../escape"], "unsafe-path"],
  [["Holiday//file"], "unsafe-path"],
  [["Holiday\\file"], "unsafe-path"],
  [["Holiday/control\u0001"], "unsafe-path"],
  [["Holiday/file", "Holiday/file/nested"], "ambiguous-path"],
])("refuses an unsafe or ambiguous path as %s", async (names, reason) => {
  expect(await refusalOf(archiveFolder(await archive(names), signal))).toBe(
    reason,
  );
});

it("tells a duplicate name apart from other ambiguous archives", async () => {
  const valid = await archive(["Holiday/a.txt", "Holiday/b.txt"]);
  const bytes = new Uint8Array(await valid.arrayBuffer());
  const duplicate = replaceAll(bytes, "Holiday/b.txt", "Holiday/a.txt");
  expect(
    await refusalOf(
      archiveFolder(new File([duplicate], "Holiday.zip"), signal),
    ),
  ).toBe("ambiguous-path");
  const appended = new Uint8Array([...bytes, 1, 2, 3]);
  expect(
    await refusalOf(archiveFolder(new File([appended], "Holiday.zip"), signal)),
  ).toBe("unreadable");
});

it("refuses symlinks", async () => {
  expect(
    await refusalOf(
      archiveFolder(await archive(["Holiday/link"], { symlink: true }), signal),
    ),
  ).toBe("unsafe-path");
});

it.each([[["Holiday/a", "Other/b"]], [["file.txt"]], [[]]])(
  "refuses a ZIP without one top-level folder (%j)",
  async (names) => {
    expect(await refusalOf(archiveFolder(await archive(names), signal))).toBe(
      "one-folder",
    );
  },
);

it("refuses encrypted entries", async () => {
  expect(
    await refusalOf(
      archiveFolder(
        await archive(["Holiday/a.txt"], { password: "secret" }),
        signal,
      ),
    ),
  ).toBe("encrypted");
});

it("refuses a ZIP over the size limit", async () => {
  const source = await archive(["Holiday/a.txt"]);
  Object.defineProperty(source, "size", { value: 64 * 1024 * 1024 + 1 });
  expect(await refusalOf(archiveFolder(source, signal))).toBe("too-large");
});

it("bounds implied folders as well as ZIP records", async () => {
  const files = Array.from(
    { length: 40 },
    (_, i) => "Holiday/" + String(i) + "/" + "sub/".repeat(25) + "one",
  );
  expect(await refusalOf(archiveFolder(await archive(files), signal))).toBe(
    "too-many-items",
  );
  // Folders count like files, and a thousand files would be packed and unpacked for nothing.
  const entries = Array.from(
    { length: 1001 },
    (_, i) => `Holiday/${String(i)}/`,
  );
  expect(await refusalOf(archiveFolder(await archive(entries), signal))).toBe(
    "too-many-items",
  );
});

it("refuses corrupt bytes without exposing parser details", async () => {
  const source = new File([new Uint8Array([1, 2, 3, 4])], "Broken.zip");
  expect(await refusalOf(archiveFolder(source, signal))).toBe("unreadable");
  expect(archiveRefusal(new Error("SENSITIVE parser detail"))).toBe(
    "unreadable",
  );
});

it.each([
  // Nextcloud stores only the DOS time, in UTC.
  ["DOS time alone", false],
  ["an extended timestamp", true],
])(
  "keeps the modified time away from UTC (%s)",
  async (_, extendedTimestamp) => {
    const modified = Date.UTC(2025, 4, 6, 15, 6, 20);
    const session = cdp() as unknown as {
      send: (method: string, params: object) => Promise<unknown>;
    };
    await session.send("Emulation.setTimezoneOverride", {
      timezoneId: "Europe/Berlin",
    });
    try {
      const zip = new ZipWriter(new BlobWriter(), { useWebWorkers: false });
      // zip.js writes the DOS time from local fields, so hand it UTC ones.
      const utc = new Date(modified);
      const lastModDate = extendedTimestamp
        ? utc
        : new Date(
            2025,
            4,
            6,
            utc.getUTCHours(),
            utc.getUTCMinutes(),
            utc.getUTCSeconds(),
          );
      await zip.add("Holiday/a.txt", new BlobReader(new Blob(["abc"])), {
        extendedTimestamp,
        lastModDate,
      });
      const root = await archiveFolder(
        new File([await zip.close()], "Holiday.zip"),
        signal,
      );
      const preview = await inspect(root, signal);
      expect(
        preview.entries.find((entry) => entry.file)?.file?.lastModified,
      ).toBe(modified);
    } finally {
      await session.send("Emulation.setTimezoneOverride", { timezoneId: "" });
    }
  },
);
