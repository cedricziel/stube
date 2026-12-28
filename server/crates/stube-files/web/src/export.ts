import type { ApiAccess } from "@stube/sdk";
import { fileContent, getChanges, listChildren } from "./api.ts";
import { hashInWorker } from "./hash.ts";

export interface ExportResult {
  directory: string;
  verified: number;
  issues: string[];
}

// create:true also opens existing entries. Check even inside a fresh directory
// because two Stube names can alias on the destination filesystem.
async function occupied(parent: FileSystemDirectoryHandle, name: string) {
  try {
    await parent.getFileHandle(name);
    return true;
  } catch (error) {
    if (error instanceof DOMException) {
      if (error.name === "NotFoundError") return false;
      if (error.name === "TypeMismatchError") return true;
    }
    throw error;
  }
}

export async function exportFolder(
  api: ApiAccess,
  root: string,
  space: string | null,
  parent: FileSystemDirectoryHandle,
  signal: AbortSignal,
  progress: (path: string) => void,
): Promise<ExportResult> {
  const directory = `Stube-${crypto.randomUUID()}`;
  const result: ExportResult = { directory, verified: 0, issues: [] };
  const { issues } = result;
  signal.throwIfAborted();
  if (await occupied(parent, directory)) throw new Error("Destination exists");
  const target = await parent.getDirectoryHandle(directory, { create: true });
  const folders = [{ id: root, dir: target, prefix: "" }];
  let since: string | undefined;
  for (const { id, dir, prefix } of folders) {
    signal.throwIfAborted();
    let listing;
    try {
      listing = await listChildren(api, id, signal);
      since ??= listing.state;
    } catch {
      signal.throwIfAborted();
      issues.push(
        `${prefix.slice(0, -1) || "Selected folder"}: could not list folder`,
      );
      continue;
    }
    for (const item of listing.items) {
      signal.throwIfAborted();
      const path = prefix + item.name;
      progress(path);
      if (item.origin !== "managed") {
        issues.push(`${path}: external item`);
        continue;
      }
      try {
        let name = item.name;
        if (await occupied(dir, name)) {
          const extension = /\.[a-z0-9]{1,16}$/i.exec(name)?.[0] ?? "";
          name = `${crypto.randomUUID()}${extension}`;
          if (await occupied(dir, name)) throw new Error("Destination exists");
          issues.push(`${path}: name conflict, using ${name}`);
        }
        if (item.kind === "folder") {
          const child = await dir.getDirectoryHandle(name, { create: true });
          folders.push({ id: item.id, dir: child, prefix: path + "/" });
          continue;
        }
        if (!item.blake3) {
          issues.push(`${path}: no checksum`);
          continue;
        }
        const { body } = await fileContent(api, item.id, false, signal);
        if (!body) throw new Error("No content");
        let handle;
        try {
          signal.throwIfAborted();
          handle = await dir.getFileHandle(name, { create: true });
          await body.pipeTo(await handle.createWritable(), { signal });
        } catch (error) {
          await body.cancel().catch(() => undefined);
          throw error;
        }
        const saved = await handle.getFile();
        signal.throwIfAborted();
        const hash = await hashInWorker(saved, signal);
        if (hash === item.blake3) result.verified++;
        else
          issues.push(
            `${path}: ${hash ? "checksum mismatch" : "could not verify"}`,
          );
      } catch {
        signal.throwIfAborted();
        issues.push(`${path}: could not copy`);
      }
    }
  }
  if (since) {
    const changes = space
      ? await getChanges(api, space, since, signal).catch(() => null)
      : null;
    signal.throwIfAborted();
    if (!changes) issues.push("Could not check for changes during export.");
    else if (
      changes.has_more ||
      changes.created.length ||
      changes.updated.length ||
      changes.destroyed.length
    )
      issues.push(
        "Space changed during export. Check for edits and export again.",
      );
  }
  return result;
}
