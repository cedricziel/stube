/**
 * Where the person's own copies of pictures lie, so that details from the export can go beside them
 * (change `photos-library-import`, design D12). It only reads.
 */
import { type ApiAccess, ProblemError } from "@stube/sdk";
import { send } from "@stube/upload";
import { type Folder, isPrivate, listNames, uuid } from "./library-destination.ts";

export interface Copy {
  readonly folder: Folder;
  readonly name: string;
  /** The capture time Photos shows, in milliseconds. */
  readonly taken: number;
}

/** Why a copy gets no details. "clip" is the video of a Live Photo, which Photos shows as its photo. */
export type NoCopy = "gone" | "clip" | "seen";

export interface Asking {
  readonly api: ApiAccess;
  readonly signal: AbortSignal;
  /** Asks again after a break or a rate limit. */
  readonly persist: <T>(ask: () => Promise<T>) => Promise<T>;
  readonly each: <T>(all: readonly T[], work: (one: T) => Promise<void>) => Promise<void>;
  readonly onAsked: (done: number, total: number) => void;
}

interface Node {
  readonly id: string;
  readonly parent: string | null;
  readonly name: string;
  readonly blake3: string | null;
}

/** What `POST /nodes/stat` takes. */
const STAT_MAX = 100;

/** The copy that the asset of each content hash stands for. */
export async function findCopies(
  asking: Asking,
  assets: ReadonlyMap<string, string>,
): Promise<ReadonlyMap<string, Copy | NoCopy>> {
  const { api, signal, persist, each } = asking;
  const files = new Map<string, { readonly file: string; readonly taken: number }>();
  const unique = [...new Set(assets.values())];
  let asked = 0;
  await each(unique, async (asset) => {
    try {
      const response = await persist(() => send(api, `/api/photos/v1/assets/${uuid(asset)}`, { signal }));
      const { source, taken_at } = (await response.json()) as { source?: { file: string }; taken_at: string };
      if (source) files.set(asset, { file: source.file, taken: Date.parse(taken_at) });
    } catch (error) {
      // Deleted since the lookup.
      if (!(error instanceof ProblemError && error.status === 404)) throw error;
    }
    asking.onAsked((asked += 1), unique.length);
  });

  const nodes = new Map<string, Node>();
  const ids = [...files.values()].map(({ file }) => file);
  for (let at = 0; at < ids.length; at += STAT_MAX) {
    const response = await persist(() =>
      send(api, "/api/files/v1/nodes/stat", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ ids: ids.slice(at, at + STAT_MAX) }),
        signal,
      }),
    );
    for (const node of ((await response.json()) as { items: readonly Node[] }).items) nodes.set(node.id, node);
  }

  const folders = new Map<string, Folder | null>();
  const copies = new Map<string, Copy | NoCopy>();
  for (const [hash, asset] of assets) {
    const file = files.get(asset);
    const node = file && nodes.get(file.file);
    if (!node) copies.set(hash, "gone");
    else if (node.blake3 !== hash) copies.set(hash, "clip");
    else if (node.parent === null) copies.set(hash, "seen");
    else {
      const id = node.parent;
      let folder = folders.get(id);
      if (folder === undefined) {
        folder = (await persist(() => isPrivate(api, id, signal)))
          ? { id, names: await persist(() => listNames(api, id, signal)) }
          : null;
        folders.set(id, folder);
      }
      copies.set(hash, folder ? { folder, name: node.name, taken: file.taken } : "seen");
    }
  }
  return copies;
}
