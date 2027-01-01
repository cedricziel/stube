import type { ModuleContext } from "@stube/sdk";
import {
  appendUpload,
  createUpload,
  createFolder,
  createFile,
  listSpaces,
  newKey,
  pathId,
} from "./api.ts";
import { identity } from "./bills.ts";
import { clientOf } from "./client.ts";

export async function fileBill(
  ctx: ModuleContext,
  signal: AbortSignal,
  key: File,
  image: File,
  supplier: string,
  text: string,
  starting: (folder: string) => void,
) {
  const transcript = new TextEncoder().encode(
    `Supplier: ${supplier.trim()}\n\n${text.trim()}\n`,
  );
  if (
    !text.trim() ||
    !supplier.trim() ||
    transcript.length > 256 * 1024 ||
    image.size > 20 * 1024 * 1024
  )
    throw new Error("Invalid scan");
  const bytes = new Uint8Array(await image.arrayBuffer());
  const starts = (prefix: number[]) => prefix.every((v, i) => bytes[i] === v);
  const ext = starts([255, 216, 255])
    ? "jpg"
    : starts([137, 80, 78, 71, 13, 10, 26, 10])
      ? "png"
      : null;
  if (!ext) throw new Error("Invalid image");
  const { Encrypter, identityToRecipient } = await import("age-encryption");
  const encrypt = new Encrypter();
  encrypt.addRecipient(await identityToRecipient(await identity(key)));
  const parts = [
    { name: `original.${ext}.age`, body: await encrypt.encrypt(bytes) },
    { name: "bill.txt.age", body: await encrypt.encrypt(transcript) },
  ];
  const { api } = ctx;
  const home = (await listSpaces(api, signal)).find(
    (space) => space.kind === "home",
  );
  if (!home) throw new Error("Missing Home");
  const { response: check } = await clientOf(api).GET(
    "/api/files/v1/nodes/{id}",
    {
      params: {
        path: { id: pathId(home.root) },
        query: { private_home_only: true },
      },
      signal,
    },
  );
  if (check.headers.get("Stube-Private-Home") !== "true")
    throw new Error("Private Home unavailable");
  const folder = "Bill-" + crypto.randomUUID().replaceAll("-", "");
  starting(folder);
  const parent = await createFolder(api, home.root, folder, signal, {
    key: newKey(),
  });
  for (const { name, body } of parts) {
    const blob = new Blob([new Uint8Array(body)]);
    const location = await createUpload(api, blob.size, null, signal);
    let offset = 0;
    for (;;) {
      const end = Math.min(offset + 8 * 1024 * 1024, blob.size);
      const result = await appendUpload(
        api,
        location,
        offset,
        blob.slice(offset, end),
        end === blob.size,
        signal,
      );
      if ("blake3" in result) {
        await createFile(
          api,
          {
            parent,
            name,
            blob: result.blake3,
            on_conflict: "fail",
            private_home_only: true,
          },
          signal,
          newKey(),
        );
        break;
      }
      if (result.offset !== end || end === blob.size)
        throw new Error("Incomplete upload");
      offset = end;
    }
  }
  return folder;
}
