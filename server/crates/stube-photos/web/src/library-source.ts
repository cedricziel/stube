/**
 * The files of an exported library, from a chosen folder or from ZIP parts (change
 * `photos-library-import`, design D2). The export is untrusted: an unsafe entry is refused here and
 * never read. ZIP files are read in place; nothing is extracted to disk.
 */
import {
  BlobReader,
  ZipReader,
  type FileEntry,
} from "@zip.js/zip.js/index-native.js";
import { NOTES } from "./library-notes.ts";

export interface Source {
  /** `/`-separated, NFC, without unsafe segments. */
  readonly path: string;
  /** Which ZIP it came from; 0 for loose files. Two parts can hold the same path. */
  readonly part: number;
  readonly size: number;
  /** The file's own date, in milliseconds; in a ZIP usually the day of the export. */
  readonly modified: number;
  /** Reads the bytes. It never gives more than `size`. */
  open(signal: AbortSignal): Promise<Blob>;
}

export interface Refused {
  readonly path: string;
  readonly reason: string;
}

export interface Selection {
  readonly sources: readonly Source[];
  readonly refused: readonly Refused[];
  /** The names of parts that could not be read to their end; what they hold is not known. */
  readonly unreadable: readonly string[];
  /** The parts that the numbers of the others say there must be. */
  readonly missing: readonly string[];
}

/** The most entries one selection may have. */
export const MAX_ENTRIES = 500_000;
const MAX_DEPTH = 32;
/** Deflate packs photos hardly at all; far more than this is a bomb. */
const MAX_RATIO = 200;
const RATIO_SLACK = 1024 * 1024;

export class TooManyEntries extends Error {}

const unsafe = (path: string): boolean => {
  const parts = path.split("/");
  return (
    parts.length > MAX_DEPTH + 1 ||
    parts.some(
      (part) =>
        part === "" ||
        part === "." ||
        part === ".." ||
        /[\\\p{Cc}]/u.test(part),
    )
  );
};

/** What to show for a path that may hold anything. */
const shown = (path: string): string =>
  path.replace(/\p{Cc}/gu, "\uFFFD").slice(0, 500);

function refusal(entry: FileEntry, path: string): string | null {
  const kind = (entry.externalFileAttributes >>> 16) & 0o170000;
  if (unsafe(path)) return NOTES.unsafePath;
  if (entry.encrypted) return NOTES.encrypted;
  if (entry.symlink || (kind !== 0 && kind !== 0o100000))
    return NOTES.irregular;
  if (entry.uncompressedSize > entry.compressedSize * MAX_RATIO + RATIO_SLACK)
    return NOTES.bomb;
  return null;
}

/** Unpacks `entry`, stopping at the size it claims. */
async function unpack(entry: FileEntry, signal: AbortSignal): Promise<Blob> {
  let seen = 0;
  const guard = new TransformStream<Uint8Array, Uint8Array>({
    transform(chunk, controller) {
      seen += chunk.byteLength;
      if (seen > entry.uncompressedSize)
        throw new Error("The entry is larger than it says");
      controller.enqueue(chunk);
    },
  });
  const [blob] = await Promise.all([
    new Response(guard.readable).blob(),
    entry.getData(guard.writable, {
      signal,
      checkCrc32: true,
      useWebWorkers: false,
    }),
  ]);
  if (blob.size !== entry.uncompressedSize)
    throw new Error("The entry is smaller than it says");
  return blob;
}

const isZip = (file: File): boolean => /\.zip$/i.test(file.name);
const UNFINISHED = /\.(?:crdownload|part|partial|download|opdownload)$/i;
const ARCHIVE = /\.(?:tgz|tar|gz|7z|rar|bz2|xz|tbz2|txz|zst)$/i;

/**
 * The parts missing between the numbers of `names`: 2 when there are 1 and 3. Whether the last one is
 * there only a name like "2 of 3" tells. A number counts parts when it starts with 0, follows "part",
 * says of how many, or another file has the same name with another number.
 */
export function missingParts(names: readonly string[]): string[] {
  const series = new Map<
    string,
    { counts: boolean; width: number; total: string; numbers: Set<number> }
  >();
  for (const file of names) {
    const whole = file.replace(UNFINISHED, "");
    if (!/\.zip$/i.test(whole) && !ARCHIVE.test(whole)) continue;
    const stem = whole
      .replace(/(?:\.(?:zip|tar|tgz|gz|7z|rar|bz2|xz|tbz2|txz|zst))+$/i, "")
      .replace(/\s*\(\d+\)$/, "");
    const found = /^(.*?)(?<!\d)(\d{1,3})([ _-]?of[ _-]?(\d{1,3}))?$/i.exec(
      stem,
    );
    if (!found) continue;
    const [, start = "", number = "", total = "", last = "0"] = found;
    const held = series.get(start + total) ?? {
      counts: false,
      width: 0,
      total,
      numbers: new Set(),
    };
    held.numbers.add(Number(number)).add(0);
    held.counts ||=
      number.startsWith("0") ||
      total !== "" ||
      /part[ _-]?$/i.test(start) ||
      held.numbers.size > 2;
    held.width = Math.max(held.width, number.length);
    series.set(start + total, held);
    if (Number(last) > 0) held.numbers.add(Number(last) + 1);
  }
  return [...series].flatMap(([key, { counts, width, total, numbers }]) =>
    !counts
      ? []
      : Array.from({ length: Math.max(...numbers) }, (_, n) => n)
          .filter((n) => !numbers.has(n))
          .map(
            (n) =>
              `${key.slice(0, key.length - total.length)}${String(n).padStart(width, "0")}${total}.zip`,
          ),
  );
}

/** Reads what the person chose: the files of a folder, or ZIP parts. */
export async function readSelection(
  files: readonly File[],
  signal: AbortSignal,
): Promise<Selection> {
  const sources: Source[] = [];
  const refused: Refused[] = [];
  const unreadable: string[] = [];
  const count = (): void => {
    if (sources.length + refused.length >= MAX_ENTRIES)
      throw new TooManyEntries();
  };
  let part = 0;
  for (const file of files) {
    signal.throwIfAborted();
    // A ZIP inside a chosen folder is a part too: people often keep them together.
    if (UNFINISHED.test(file.name) || ARCHIVE.test(file.name)) {
      count();
      const path = shown(file.name);
      unreadable.push(path);
      refused.push({
        path,
        reason: UNFINISHED.test(file.name) ? NOTES.unfinished : NOTES.onlyZip,
      });
      continue;
    }
    if (!isZip(file)) {
      count();
      const path = (file.webkitRelativePath || file.name).normalize();
      if (unsafe(path))
        refused.push({ path: shown(path), reason: NOTES.unsafePath });
      else
        sources.push({
          path,
          part: 0,
          size: file.size,
          modified: file.lastModified,
          open: () => Promise.resolve(file),
        });
      continue;
    }
    const from = (part += 1);
    // Closing the reader would only drop its state; entries are read later, on demand.
    // One bad name may not cost the whole part, so names are judged here, one by one.
    const reader = new ZipReader(new BlobReader(file), {
      useWebWorkers: false,
      filenameValidation: "tolerant",
    });
    try {
      for await (const entry of reader.getEntriesGenerator({ signal })) {
        signal.throwIfAborted();
        if (entry.directory) continue;
        count();
        const path = entry.filename.normalize();
        const reason = refusal(entry, path);
        if (reason) refused.push({ path: shown(path), reason });
        else
          sources.push({
            path,
            part: from,
            size: entry.uncompressedSize,
            modified: entry.lastModDate.getTime(),
            open: (reading) => unpack(entry, reading),
          });
      }
    } catch (error) {
      signal.throwIfAborted();
      if (error instanceof TooManyEntries) throw error;
      const path = shown(file.name);
      unreadable.push(path);
      refused.push({ path, reason: NOTES.badZip });
    }
  }
  return {
    sources,
    refused,
    unreadable,
    missing: missingParts(files.map((file) => file.name)).map(shown),
  };
}
