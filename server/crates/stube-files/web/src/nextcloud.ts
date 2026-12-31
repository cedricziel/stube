type LocalFile = Pick<FileSystemFileHandle, "name" | "kind" | "getFile">;
export type Entry = Directory | LocalFile;
export interface Directory {
  kind: "directory";
  name: string;
  values(): AsyncIterable<Entry> | Iterable<Entry>;
}

export const picker = window as Window & {
  showDirectoryPicker?: (options: { mode: "read" }) => Promise<Directory>;
};

export interface Source {
  path: string;
  handle?: LocalFile;
  file?: File;
}

/** Why something is left out. The words are part of saved progress, so they never change. */
export type GapReason =
  | "unreadable folder"
  | "unsupported name or depth"
  | "name conflict"
  | "Nextcloud client file"
  | "unreadable file";

export interface Gap {
  path: string;
  why: GapReason;
}

export interface Preview {
  root: Directory;
  entries: Source[];
  name: string;
  files: number;
  folders: number;
  bytes: number;
  gaps: Gap[];
}

export function supported(name: string) {
  return (
    name.length > 0 &&
    name !== "." &&
    name !== ".." &&
    name.trim() === name &&
    !/[\\/\p{Cc}]/u.test(name) &&
    new TextEncoder().encode(name.normalize()).length <= 255
  );
}

// The desktop client's own records, which it never uploads (its csync_exclude.cpp).
const clientFile =
  /^\.(?:_?sync_.*\.db|csync_journal\.db|(?:(?:next|own)cloudsync|nextcloudpermissions)\.log)/i;

export async function inspect(
  root: Directory,
  signal: AbortSignal,
): Promise<Preview> {
  // Match Files' NFC sibling keys before opening either conflicting entry.
  const { caseFold } = await import("unicode-case-folding");
  const key = (name: string) => caseFold(name.normalize()).normalize();
  const result: Preview = {
    root,
    entries: [],
    name: root.name,
    files: 0,
    folders: 0,
    bytes: 0,
    gaps: [],
  };
  const pending = [{ dir: root, path: "", depth: 0 }];
  for (const { dir, path, depth } of pending) {
    signal.throwIfAborted();
    const entries: Entry[] = [];
    const counts = new Map<string, number>();
    try {
      for await (const entry of dir.values()) {
        signal.throwIfAborted();
        const id = key(entry.name);
        counts.set(id, (counts.get(id) ?? 0) + 1);
        entries.push(entry);
      }
    } catch (error) {
      signal.throwIfAborted();
      if (!path) throw error;
      result.gaps.push({ path, why: "unreadable folder" });
      continue;
    }
    result.entries.push({ path });
    result.folders++;
    for (const entry of entries) {
      signal.throwIfAborted();
      const child = path ? `${path}/${entry.name}` : entry.name;
      if (!supported(entry.name) || depth >= 31) {
        result.gaps.push({ path: child, why: "unsupported name or depth" });
      } else if (counts.get(key(entry.name)) !== 1) {
        result.gaps.push({ path: child, why: "name conflict" });
      } else if (entry.kind === "file" && clientFile.test(entry.name)) {
        result.gaps.push({ path: child, why: "Nextcloud client file" });
      } else if (entry.kind === "directory") {
        pending.push({ dir: entry, path: child, depth: depth + 1 });
      } else {
        try {
          const file = await entry.getFile();
          result.entries.push({ path: child, file, handle: entry });
          result.files++;
          result.bytes += file.size;
        } catch {
          signal.throwIfAborted();
          result.gaps.push({ path: child, why: "unreadable file" });
        }
      }
    }
  }
  signal.throwIfAborted();
  return result;
}

export function manifest(preview: Preview) {
  const entries = preview.entries.map(({ path, file }) =>
    JSON.stringify([path, file?.size, file?.lastModified]),
  );
  return JSON.stringify([
    preview.name,
    entries.sort(),
    preview.gaps.map(({ path, why }) => `${path} — ${why}`).sort(),
  ]);
}
