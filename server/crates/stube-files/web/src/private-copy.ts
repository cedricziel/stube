import { ProblemError, type ApiAccess } from "@stube/sdk";
import { INSUFFICIENT_STORAGE, noSpaceMessage } from "@stube/upload";
import { childrenNamed, appendUpload, startUpload, pathId, type FileNode } from "./api.ts";
import { clientOf } from "./client.ts";
import { hashInWorker } from "./hash.ts";
import { inspect, manifest, type Preview, type Source } from "./nextcloud.ts";

import { withProgress, type Progress } from "./trial-progress.ts";

interface RecordEntry extends Source {
  expected?: string;
  key?: string;
  uploadKey?: string;
  started?: number;
  id?: string;
  blob?: string;
}

export interface Trial {
  name: string;
  home: string;
  account: string;
  household: string;
  rows: RecordEntry[];
  progress?: Progress;
}

function matches(item: FileNode, row: RecordEntry, name: string, parent: string) {
  return (
    item.id === row.id &&
    item.parent === parent &&
    item.name === name.normalize() &&
    (row.file
      ? item.kind === "file" &&
        item.available &&
        item.size === row.file.size &&
        item.blake3 === row.blob &&
        Date.parse(item.modified_at) === row.file.lastModified
      : item.kind === "folder")
  );
}

export async function copyPrivate(
  api: ApiAccess,
  trial: Trial,
  preview: Preview,
  signal: AbortSignal,
  progress: (index: number) => void,
) {
  const client = clientOf(api);
  async function check(id: string) {
    const { data, response } = await client.GET("/api/files/v1/nodes/{id}", {
      params: { path: { id: pathId(id) }, query: { private_home_only: true } },
      signal,
      init: { cache: "no-store" },
    });
    const item = data as FileNode;
    if (response.headers.get("Stube-Private-Home") !== "true" || item.id !== id)
      throw new Error("Unconfirmed access");
    return item;
  }

  const home = trial.home;
  if (manifest(await inspect(preview.root, signal)) !== manifest(preview)) throw new Error("Source changed");
  async function identity() {
    const { data: session } = await client.GET("/api/v1/me/session", { signal, init: { cache: "no-store" } });
    if (session.account_id !== trial.account || session.household_id !== trial.household)
      throw new Error("Session changed");
  }
  await identity();
  const folders = new Map<string, RecordEntry>();
  const parentOf = (path: string) => path.slice(0, Math.max(0, path.lastIndexOf("/")));
  const leaf = (path: string) => path.slice(path.lastIndexOf("/") + 1) || trial.name;
  const parentId = (path: string) => {
    const id = path ? folders.get(parentOf(path))?.id : home;
    if (!id) throw new Error("Missing parent");
    return id;
  };
  const checkPath = async (path: string) => {
    await check(home);
    while (path) {
      path = parentOf(path);
      const dir = folders.get(path);
      if (!dir?.id || !matches(await check(dir.id), dir, leaf(path), parentId(path)))
        throw new Error("Folder moved");
    }
  };

  return withProgress(trial, preview, signal, async (save) => {
    for (const [index, row] of trial.rows.entries()) {
      signal.throwIfAborted();
      progress(index);
      const parent = parentId(row.path);
      const name = leaf(row.path);
      const file = row.file;
      if (row.id || file) await checkPath(row.path);
      if (file) {
        if (!row.handle) throw new Error("Missing file handle");
        signal.throwIfAborted();
        const hash = row.expected;
        if (!hash || (row.blob && row.blob !== hash)) throw new Error("Source changed");
        if (!row.blob) {
          await checkPath(row.path);
          await identity();
          row.uploadKey ??= `"${crypto.randomUUID()}"`;
          save();
          const { location, completion } = await startUpload(api, file.size, hash, signal, row.uploadKey);
          await checkPath(row.path);
          await identity();
          const uploaded = completion ?? (await appendUpload(api, location, 0, file, true, signal));
          if (!("blake3" in uploaded) || uploaded.blake3 !== hash) throw new Error("Upload mismatch");
          row.blob = hash;
        }
        signal.throwIfAborted();
        const current = await row.handle.getFile();
        signal.throwIfAborted();
        if (current.lastModified !== file.lastModified || (await hashInWorker(current, signal)) !== hash)
          throw new Error("Source changed");
      }
      if (!row.id) {
        await checkPath(row.path);
        row.key ??= `"${crypto.randomUUID()}"`;
        row.started ??= Date.now();
        const elapsed = Date.now() - row.started;
        if (elapsed < 0 || elapsed >= 23 * 3600000) throw new Error("Expired retry");
        save();
        const data = { name, parent, private_home_only: true };
        const params = { header: { "Idempotency-Key": row.key } };
        const made = file
          ? await client.POST("/api/files/v1/files", {
              params,
              body: {
                ...data,
                blob: row.blob ?? "",
                on_conflict: "fail",
                modified_at: new Date(file.lastModified).toISOString(),
              },
              signal,
            })
          : await client.POST("/api/files/v1/folders", { params, body: data, signal });
        const { id } = made.data;
        if (!/^stube:files:(file|folder):[0-9a-f-]{36}$/u.test(id)) throw new Error("Missing identity");
        row.id = id;
        save();
      }
      if (!matches(await check(row.id), row, name, parent)) throw new Error("Private copy changed");
      const listed = (await childrenNamed(api, parent, name, signal)).find((item) => item.id === row.id);
      if (!listed || !matches(listed, row, name, parent)) throw new Error("Listing mismatch");
      if (!file) folders.set(row.path, row);
      progress(index + 1);
    }
  });
}

export function copyProblem(error: unknown) {
  if (error instanceof ProblemError) {
    if (error.type === "urn:stube:problem:files:name-conflict")
      return "Name taken. Close and preview with another destination.";
    if (error.type === INSUFFICIENT_STORAGE) return noSpaceMessage(error);
  }
  if (error instanceof Error) {
    if (error.message === "Busy" || error.message === "Progress changed")
      return "Another window has used this destination. Close and preview again.";
    if (error.message === "Invalid progress" || error instanceof SyntaxError) return "Saved progress is damaged. Check Files and forget this record before starting again.";
    if (error instanceof DOMException && ["SecurityError","QuotaExceededError"].includes(error.name)) return "Allow storage in a private browser profile with enough space for progress.";
    if (error.message === "Expired retry")
      return "The retry window expired. Check Files and choose a new destination.";
    if (error.message === "Session changed") return "Sign back in to the original account and household.";
    if (error.message === "Source changed") return "The source changed or could not be read. Preview again.";
    if (error.message.includes("mismatch") || error.message === "Private copy changed")
      return "Verification failed. Keep both copies and preview again.";
  }
  return "Check access, sharing and your connection. Earlier copies may now be visible.";
}
