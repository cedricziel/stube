import { blake3Hex } from "./blake3.ts";
import { hashInWorker } from "./hash.ts";
import { manifest, type Preview } from "./nextcloud.ts";
import type { Trial } from "./private-copy.ts";

export interface Progress {
  key: string;
  saved: string;
}

const digest = (data: unknown) => blake3Hex(new Blob([JSON.stringify(data)]));

type Saved = Pick<
  Trial["rows"][number],
  "key" | "id" | "uploadKey" | "started" | "blob"
>;
function state({ key, id, uploadKey, started, blob }: Saved) {
  return { key, id, uploadKey, started, blob };
}

function restore(trial: Trial, saved: string, source: string) {
  const record = JSON.parse(saved) as { source: string; rows: Saved[] };
  if (
    record.source !== source ||
    !Array.isArray(record.rows) ||
    record.rows.length !== trial.rows.length
  )
    throw new Error("Source changed");
  const validKey = (key: unknown) =>
    typeof key === "string" && /^"[0-9a-f-]{36}"$/u.test(key);
  let pending = false;
  for (const [index, row] of trial.rows.entries()) {
    const item = record.rows[index];
    if (
      !item ||
      typeof item !== "object" ||
      Array.isArray(item) ||
      JSON.stringify(item) !== JSON.stringify(state(item)) ||
      (pending && Object.keys(item).length > 0) ||
      (item.id !== undefined &&
        (!item.key ||
          typeof item.id !== "string" ||
          !item.id.startsWith(
            row.file ? "stube:files:file:" : "stube:files:folder:",
          ) ||
          !/^stube:files:(file|folder):[0-9a-f-]{36}$/u.test(item.id))) ||
      (item.key !== undefined &&
        (!Number.isSafeInteger(item.started) || !validKey(item.key))) ||
      (item.key === undefined && item.started !== undefined) ||
      (item.uploadKey !== undefined &&
        (!row.file || !validKey(item.uploadKey))) ||
      (item.blob !== undefined &&
        (!item.uploadKey || item.blob !== row.expected)) ||
      (row.file && item.key && !item.blob)
    )
      throw new Error("Invalid progress");
    if (!item.id) pending = true;
  }
  record.rows.forEach((item, index) => {
    const row = trial.rows[index];
    if (row) Object.assign(row, state(item));
  });
}

export async function withProgress(
  trial: Trial,
  preview: Preview,
  signal: AbortSignal,
  transfer: (save: () => void) => Promise<void>,
) {
  const key =
    "stube.files.trial." +
    (await digest([
      trial.account,
      trial.household,
      trial.home,
      trial.name.normalize(),
    ]));
  return navigator.locks.request(key, { ifAvailable: true }, async (lock) => {
    signal.throwIfAborted();
    if (!lock) throw new Error("Busy");
    const saved = localStorage.getItem(key);
    if (trial.progress && trial.progress.saved !== saved)
      throw new Error("Progress changed");
    if (saved !== null && !trial.progress) {
      trial.progress = { key, saved };
      return false;
    }

    const hashes = [];
    for (const row of trial.rows) {
      signal.throwIfAborted();
      if (row.file) {
        const hash = await hashInWorker(row.file, signal);
        if (!hash) throw new Error("Source changed");
        hashes.push(hash);
        row.expected = hash;
      }
    }
    const source = await digest([manifest(preview), hashes]);
    if (saved !== null) restore(trial, saved, source);
    function save() {
      signal.throwIfAborted();
      const value = JSON.stringify({ source, rows: trial.rows.map(state) });
      localStorage.setItem(key, value);
      trial.progress = { key, saved: value };
    }
    save();
    await transfer(save);
    localStorage.removeItem(key);
    return true;
  });
}

export async function forget(progress: Progress) {
  await navigator.locks.request(progress.key, { ifAvailable: true }, (lock) => {
    if (!lock || localStorage.getItem(progress.key) !== progress.saved)
      throw new Error("Progress changed");
    localStorage.removeItem(progress.key);
  });
}
