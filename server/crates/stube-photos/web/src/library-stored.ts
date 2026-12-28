/**
 * Where the person's own copies of pictures lie, so that details from the export can go beside them
 * (change `photos-library-import`, design D12). It only reads.
 */
import { type ApiAccess, ProblemError } from "@stube/sdk";
import { send } from "@stube/upload";
import { type Folder, isPrivate, isSignedOut, listNames, uuid } from "./library-destination.ts";

export interface Copy {
  readonly folder: Folder;
  readonly name: string;
  /** The capture time Photos shows, in milliseconds. */
  readonly taken: number;
  /** The picture itself or the person says so, so details from the export do not change it. */
  readonly dated: boolean;
}

/**
 * Why a copy gets no details. "clip" is the video of a Live Photo, which Photos shows as its photo;
 * "seen" is one that others can see, and "unanswered" one that the server keeps failing for.
 */
export type NoCopy = "gone" | "clip" | "changed" | "seen" | "unanswered";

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
/** After so many failures each further question is asked once only. */
const PATIENCE = 10;
/** Where Photos takes a time from when the picture states none. */
const GUESSED = new Set(["file-name", "file-time"]);

interface Asset {
  readonly kind: string;
  readonly taken_at: string;
  readonly sources?: { readonly taken: string };
  readonly source?: { readonly file: string };
  readonly seen_by_others?: boolean;
}

async function readAsset(api: ApiAccess, asset: string, signal: AbortSignal): Promise<Asset> {
  const response = await send(api, `/api/photos/v1/assets/${uuid(asset)}`, { signal, cache: "no-store" });
  return (await response.json()) as Asset;
}

/** An older server cannot say who sees a picture, which counts as someone. */
const seen = (asset: Asset): boolean => asset.seen_by_others !== false;

/** Whether anyone else can see the picture now: through its file, an album or a link. */
export const isSeen = async (api: ApiAccess, asset: string, signal: AbortSignal): Promise<boolean> =>
  seen(await readAsset(api, asset, signal));

/** The copy that the asset of each content hash stands for. `videos` are the hashes of videos. */
export async function findCopies(
  asking: Asking,
  assets: ReadonlyMap<string, string>,
  videos: ReadonlySet<string>,
): Promise<ReadonlyMap<string, Copy | NoCopy>> {
  const { api, signal, persist, each } = asking;
  let failures = 0;
  /** What the server says, or why it says nothing. A lost connection or session ends it for all. */
  const answered = async <T>(ask: () => Promise<T>): Promise<T | "gone" | "unanswered"> => {
    try {
      return await (failures < PATIENCE ? persist(ask) : ask());
    } catch (error) {
      if (!(error instanceof ProblemError) || isSignedOut(error)) throw error;
      if (error.status === 404) return "gone";
      failures += 1;
      return "unanswered";
    }
  };

  const found = new Map<string, Asset | "gone" | "unanswered">();
  const unique = [...new Set(assets.values())];
  await each(unique, async (asset) => {
    found.set(asset, await answered(() => readAsset(api, asset, signal)));
    asking.onAsked(found.size, unique.length);
  });

  const nodes = new Map<string, Node | "unanswered">();
  const ids = [...found.values()].flatMap((asset) => (typeof asset === "string" ? [] : (asset.source?.file ?? [])));
  for (let at = 0; at < ids.length; at += STAT_MAX) {
    const part = ids.slice(at, at + STAT_MAX);
    const items = await answered(async () => {
      const response = await send(api, "/api/files/v1/nodes/stat", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ ids: part }),
        signal,
      });
      return ((await response.json()) as { items: readonly Node[] }).items;
    });
    if (typeof items === "string") for (const id of part) nodes.set(id, "unanswered");
    else for (const node of items) nodes.set(node.id, node);
  }

  const folders = new Map<string, Folder | NoCopy>();
  const folderOf = async (id: string): Promise<Folder | NoCopy> => {
    const held = folders.get(id);
    if (held) return held;
    const folder = await answered(async () =>
      (await isPrivate(api, id, signal)) ? { id, names: await listNames(api, id, signal) } : "seen",
    );
    folders.set(id, folder);
    return folder;
  };
  const copyOf = async (hash: string, id: string): Promise<Copy | NoCopy> => {
    const asset = found.get(id) ?? "gone";
    if (typeof asset === "string") return asset;
    const node = nodes.get(asset.source?.file ?? "") ?? "gone";
    if (typeof node === "string") return node;
    if (node.blake3 !== hash) return videos.has(hash) && asset.kind === "photo" ? "clip" : "changed";
    if (seen(asset) || node.parent === null) return "seen";
    const folder = await folderOf(node.parent);
    if (typeof folder === "string") return folder;
    const dated = !GUESSED.has(asset.sources?.taken ?? "");
    return { folder, name: node.name, taken: Date.parse(asset.taken_at), dated };
  };
  const copies = new Map<string, Copy | NoCopy>();
  for (const [hash, asset] of assets) copies.set(hash, await copyOf(hash, asset));
  return copies;
}
