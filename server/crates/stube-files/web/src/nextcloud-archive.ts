import {
  BlobReader,
  ERR_AMBIGUOUS_ARCHIVE,
  ERR_UNSAFE_FILENAME,
  WARNING_DUPLICATE_FILENAME,
  Uint8ArrayWriter,
  ZipReader,
  type FileEntry,
} from "@zip.js/zip.js/index-native.js";
import type { Directory, Entry } from "./nextcloud.ts";

const limit = 64 * 1024 * 1024;

/** Why a ZIP cannot be used for the trial, without exposing parser details. */
export type ArchiveRefusal =
  | "too-large"
  | "too-many-items"
  | "encrypted"
  | "unsafe-path"
  | "ambiguous-path"
  | "one-folder"
  | "unreadable";

export class ArchiveError extends Error {
  readonly refusal: ArchiveRefusal;

  constructor(refusal: ArchiveRefusal) {
    super(refusal);
    this.name = "ArchiveError";
    this.refusal = refusal;
  }
}

/** The safe refusal kind for an error thrown while reading a ZIP. */
export function archiveRefusal(error: unknown): ArchiveRefusal {
  return error instanceof ArchiveError ? error.refusal : "unreadable";
}

function directory(name: string) {
  const children = new Map<string, Entry>();
  return {
    kind: "directory" as const,
    name,
    children,
    values: () => children.values(),
  };
}

// Nextcloud writes only the ZIP format's DOS time, in UTC. The format names no
// zone and zip.js reads it as local time. An extra field carries an instant.
function modified(entry: FileEntry) {
  const instant = [
    entry.extraFieldExtendedTimestamp,
    entry.extraFieldNTFS,
    entry.extraFieldUnixType1,
    entry.extraFieldPkwareUnix,
  ].some((field) => field?.lastModDate);
  if (instant) return entry.lastModDate.getTime();
  const dos = Number(entry.rawLastModDate);
  return Math.max(
    Date.UTC(1980, 0, 1),
    Date.UTC(
      1980 + (dos >>> 25),
      ((dos >>> 21) & 15) - 1,
      (dos >>> 16) & 31,
      (dos >>> 11) & 31,
      (dos >>> 5) & 63,
      (dos & 31) * 2,
    ),
  );
}

/** The document picker grants a single read. Never extract paths onto the device. */
export async function archiveFolder(
  source: File,
  signal: AbortSignal,
): Promise<Directory> {
  if (source.size > limit) throw new ArchiveError("too-large");
  const reader = new ZipReader(new BlobReader(source), {
    useWebWorkers: false,
    strictness: "strict",
    checkCrc32: true,
    checkOverlappingEntry: true,
  });
  const top = directory("");
  const folders = new Map([["", top]]);
  const seen = new Set<string>();
  let total = 0;
  let nodes = 0;
  try {
    for await (const entry of reader.getEntriesGenerator({ signal })) {
      signal.throwIfAborted();
      total += entry.uncompressedSize;
      const path = entry.directory
        ? entry.filename.replace(/\/$/u, "")
        : entry.filename;
      const parts = path.split("/");
      const kind = (entry.externalFileAttributes >>> 16) & 0o170000;
      if (total > limit) throw new ArchiveError("too-large");
      if (entry.encrypted) throw new ArchiveError("encrypted");
      if (
        entry.symlink ||
        (kind !== 0 && kind !== (entry.directory ? 0o040000 : 0o100000)) ||
        (entry.directory && entry.uncompressedSize !== 0) ||
        parts.length > 33 ||
        parts.some(
          (p) => !p || p === ".." || p === "." || /[\\\p{Cc}]/u.test(p),
        )
      )
        throw new ArchiveError("unsafe-path");
      if (seen.size >= 1000) throw new ArchiveError("too-many-items");
      if (seen.has(path)) throw new ArchiveError("ambiguous-path");
      seen.add(path);
      let parent = top;
      let prefix = "";
      for (const name of parts) {
        if (!parent.children.has(name) && ++nodes > 1000)
          throw new ArchiveError("too-many-items");
        prefix = prefix ? prefix + "/" + name : name;
        if (!entry.directory && prefix === path) {
          if (parent.children.has(name))
            throw new ArchiveError("ambiguous-path");
          const bytes = await entry.getData(new Uint8ArrayWriter(), { signal });
          const lastModified = modified(entry);
          if (!Number.isFinite(lastModified))
            throw new ArchiveError("unreadable");
          const file = new File([bytes], name, { lastModified });
          parent.children.set(name, {
            name,
            kind: "file",
            getFile: () => Promise.resolve(file),
          });
        } else {
          let folder = folders.get(prefix);
          if (!folder) {
            if (parent.children.has(name))
              throw new ArchiveError("ambiguous-path");
            folder = directory(name);
            parent.children.set(name, folder);
            folders.set(prefix, folder);
          }
          parent = folder;
        }
      }
    }
    const root = top.children.values().next().value;
    if (top.children.size !== 1 || root?.kind !== "directory")
      throw new ArchiveError("one-folder");
    return root;
  } catch (error) {
    signal.throwIfAborted();
    if (error instanceof ArchiveError) throw error;
    if (error instanceof Error && error.message === ERR_UNSAFE_FILENAME)
      throw new ArchiveError("unsafe-path");
    // Only a repeated filename is a naming conflict; appended, prepended or
    // mismatched archive data stays an unreadable archive.
    if (
      error instanceof Error &&
      error.message === ERR_AMBIGUOUS_ARCHIVE &&
      (error as Error & { reason?: unknown }).reason ===
        WARNING_DUPLICATE_FILENAME
    )
      throw new ArchiveError("ambiguous-path");
    throw new ArchiveError("unreadable");
  } finally {
    await reader.close().catch(() => undefined);
  }
}
