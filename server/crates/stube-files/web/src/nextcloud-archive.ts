import {
  BlobReader,
  Uint8ArrayWriter,
  ZipReader,
  type FileEntry,
} from "@zip.js/zip.js/index-native.js";
import type { Directory, Entry } from "./nextcloud.ts";

const limit = 64 * 1024 * 1024;

function directory(name: string) {
  const children = new Map<string, Entry>();
  return { kind: "directory" as const, name, children, values: () => children.values() };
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
export async function archiveFolder(source: File, signal: AbortSignal): Promise<Directory> {
  if (source.size > limit) throw new Error("Archive too large");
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
      const path = entry.directory ? entry.filename.replace(/\/$/u, "") : entry.filename;
      const parts = path.split("/");
      const kind = (entry.externalFileAttributes >>> 16) & 0o170000;
      if (
        seen.size >= 1000 ||
        seen.has(path) ||
        total > limit ||
        entry.encrypted ||
        entry.symlink ||
        (kind !== 0 && kind !== (entry.directory ? 0o040000 : 0o100000)) ||
        (entry.directory && entry.uncompressedSize !== 0) ||
        parts.length > 33 ||
        parts.some((p) => !p || p === ".." || p === "." || /[\\\p{Cc}]/u.test(p))
      )
        throw new Error("Unsupported archive");
      seen.add(path);
      let parent = top;
      let prefix = "";
      for (const name of parts) {
        if (!parent.children.has(name) && ++nodes > 1000) throw new Error("Too many items");
        prefix = prefix ? prefix + "/" + name : name;
        if (!entry.directory && prefix === path) {
          if (parent.children.has(name)) throw new Error("Ambiguous path");
          const bytes = await entry.getData(new Uint8ArrayWriter(), { signal });
          const lastModified = modified(entry);
          if (!Number.isFinite(lastModified)) throw new Error("Invalid date");
          const file = new File([bytes], name, { lastModified });
          parent.children.set(name, { name, kind: "file", getFile: () => Promise.resolve(file) });
        } else {
          let folder = folders.get(prefix);
          if (!folder) {
            if (parent.children.has(name)) throw new Error("Ambiguous path");
            folder = directory(name);
            parent.children.set(name, folder);
            folders.set(prefix, folder);
          }
          parent = folder;
        }
      }
    }
    const root = top.children.values().next().value;
    if (top.children.size !== 1 || root?.kind !== "directory") throw new Error("Choose one folder");
    return root;
  } finally {
    await reader.close();
  }
}
