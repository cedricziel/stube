import type { ModuleContext } from "@stube/sdk";
import { fileContent, listChildren, listSpaces, type FileNode } from "./api.ts";

export interface Match {
  supplier: string;
  folder: string;
  original: FileNode;
}

export async function identity(file: File) {
  if (file.size > 16384) throw new Error("Invalid key file");
  const keys = (await file.text())
    .split(/\r?\n/)
    .filter((line) => line.startsWith("AGE-SECRET-KEY-"));
  const [key] = keys;
  if (!key || keys.length !== 1) throw new Error("Choose one bill identity");
  return key;
}

async function readKey(file: File) {
  const key = await identity(file);
  const { Decrypter } = await import("age-encryption");
  const reader = new Decrypter();
  reader.addIdentity(key);
  return reader;
}

async function encrypted(
  ctx: ModuleContext,
  file: FileNode,
  limit: number,
  signal: AbortSignal,
) {
  const { body } = await fileContent(ctx.api, file.id, false, signal);
  if (!body) throw new Error("Missing file");
  const reader = body.getReader();
  const chunks: Uint8Array<ArrayBuffer>[] = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.length;
    if (size > limit + 8192) {
      await reader.cancel();
      return null;
    }
    chunks.push(value);
  }
  return new Uint8Array(await new Blob(chunks).arrayBuffer());
}

const normalize = (text: string) =>
  text.toLowerCase().trim().replace(/\s+/gu, " ");

export async function findBills(
  ctx: ModuleContext,
  key: File,
  phrase: string,
  signal: AbortSignal,
) {
  const reader = await readKey(key);
  const query = normalize(phrase);
  const home = (await listSpaces(ctx.api, signal)).find(
    (space) => space.kind === "home",
  );
  if (!home || !query) throw new Error("Missing Home or phrase");
  const matches: Match[] = [];
  let incomplete = false;
  for (const folder of (await listChildren(ctx.api, home.root, signal)).items) {
    if (
      folder.kind !== "folder" ||
      folder.origin !== "managed" ||
      !/^Bill-[a-f0-9]{32}$/u.test(folder.name)
    )
      continue;
    const { items } = await listChildren(ctx.api, folder.id, signal);
    const files = items.filter(
      (item) => item.kind === "file" && item.origin === "managed",
    );
    const transcript = files.find((item) => item.name === "bill.txt.age");
    const original = files.find((item) =>
      /^original\.(jpg|png)\.age$/u.test(item.name),
    );
    if (!transcript || !original) {
      incomplete = true;
      continue;
    }
    const data = await encrypted(ctx, transcript, 256 * 1024, signal);
    const text = data && (await reader.decrypt(data, "text").catch(() => null));
    if (!text?.startsWith("Supplier: ") || !text.includes("\n")) {
      incomplete = true;
      continue;
    }
    const split = text.indexOf("\n");
    if (normalize(text.slice(split + 1)).includes(query)) {
      matches.push({
        supplier: text.slice("Supplier: ".length, split),
        folder: folder.name,
        original,
      });
    }
  }
  return { matches, incomplete };
}

function originalFile(match: Match, bytes: Uint8Array<ArrayBuffer>) {
  const name = match.original.name.slice(0, -4);
  return new File([bytes], name, {
    type: name.endsWith(".png") ? "image/png" : "image/jpeg",
  });
}

export function canExportCopy(match: Match) {
  return (
    typeof navigator.share === "function" &&
    typeof navigator.canShare === "function" &&
    navigator.canShare({
      files: [originalFile(match, new Uint8Array([0]))],
    })
  );
}

export async function exportBill(
  ctx: ModuleContext,
  key: File,
  match: Match,
  signal: AbortSignal,
) {
  const reader = await readKey(key);
  const data = await encrypted(ctx, match.original, 20 * 1024 * 1024, signal);
  if (!data) throw new Error("Oversized original");
  const image = await reader.decrypt(data);
  signal.throwIfAborted();
  return originalFile(match, new Uint8Array(image));
}
