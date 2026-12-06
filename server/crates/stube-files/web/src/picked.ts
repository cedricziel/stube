/**
 * Turns dropped, picked or pasted files into upload requests (files design D21), keeping the
 * folders they came in so the queue can recreate them.
 */
import type { UploadRequest } from "./upload.ts";

const fileOf = (entry: FileSystemFileEntry): Promise<File> =>
  new Promise((resolve, reject) => {
    entry.file(resolve, reject);
  });

/** Every child of a dropped folder; a reader hands them out in batches until one is empty. */
async function childrenOf(
  entry: FileSystemDirectoryEntry,
): Promise<FileSystemEntry[]> {
  const reader = entry.createReader();
  const children: FileSystemEntry[] = [];
  for (;;) {
    const batch = await new Promise<FileSystemEntry[]>((resolve, reject) => {
      reader.readEntries(resolve, reject);
    });
    if (batch.length === 0) return children;
    children.push(...batch);
  }
}

/** What a drop, paste or pick yields for one target folder. */
export interface Picked {
  readonly requests: readonly UploadRequest[];
  /** Folders with nothing below them, as paths under the target; uploads create the rest. */
  readonly folders: readonly (readonly string[])[];
  /** Names of entries the browser could not read. */
  readonly unreadable: readonly string[];
}

const NOTHING: Picked = { requests: [], folders: [], unreadable: [] };

const merge = (parts: readonly Picked[]): Picked => ({
  requests: parts.flatMap((p) => p.requests),
  folders: parts.flatMap((p) => p.folders),
  unreadable: parts.flatMap((p) => p.unreadable),
});

const request = (
  file: File,
  parent: string,
  path: readonly string[],
): UploadRequest =>
  path.length > 0 ? { file, parent, path } : { file, parent };

/** A dropped entry's contents, in order; siblings are read at once, and one bad entry spares the rest. */
async function walk(
  entry: FileSystemEntry,
  parent: string,
  path: readonly string[],
): Promise<Picked> {
  try {
    if (entry.isFile) {
      const file = await fileOf(entry as FileSystemFileEntry);
      return { ...NOTHING, requests: [request(file, parent, path)] };
    }
    const inner = [...path, entry.name];
    const children = await childrenOf(entry as FileSystemDirectoryEntry);
    if (children.length === 0) return { ...NOTHING, folders: [inner] };
    return merge(
      await Promise.all(children.map((child) => walk(child, parent, inner))),
    );
  } catch (error) {
    console.error(error);
    return { ...NOTHING, unreadable: [entry.name] };
  }
}

/** The files and folder trees of a drop or paste, for `parent`. */
export async function fromDrop(
  data: DataTransfer,
  parent: string,
): Promise<Picked> {
  // Entries must be taken before the first await: the browser empties the transfer after the event.
  const entries = [...data.items].flatMap((item) =>
    item.kind === "file" ? (item.webkitGetAsEntry() ?? []) : [],
  );
  if (entries.length === 0) return fromPicker([...data.files], parent);
  return merge(
    await Promise.all(entries.map((entry) => walk(entry, parent, []))),
  );
}

/** Picked files; a picked folder's files carry their path in `webkitRelativePath`. */
export function fromPicker(files: Iterable<File>, parent: string): Picked {
  return {
    ...NOTHING,
    requests: [...files].map((file) =>
      request(file, parent, file.webkitRelativePath.split("/").slice(0, -1)),
    ),
  };
}
