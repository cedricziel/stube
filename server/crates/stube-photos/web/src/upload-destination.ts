/**
 * Which files Photos takes, and the folder they go to: one in the person's home space that nobody
 * else can see (change `photos-web-upload`, design D3 and D4).
 */
import { type ApiAccess, ProblemError } from "@stube/sdk";
import { send } from "@stube/upload";

/** `media_kind` and `extension_kind` of the module's ingest. */
const TYPES = new Set(
  [
    "jpeg png webp avif heic heif gif tiff x-adobe-dng x-canon-cr2 x-canon-cr3 x-nikon-nef",
    "x-sony-arw x-fuji-raf x-olympus-orf x-panasonic-rw2",
  ]
    .join(" ")
    .split(" ")
    .map((subtype) => `image/${subtype}`)
    .concat(
      ["mp4", "quicktime", "x-matroska", "webm", "3gpp", "x-msvideo"].map(
        (subtype) => `video/${subtype}`,
      ),
    ),
);
const EXTENSIONS = new Set(
  "jpg jpeg png webp avif heic heif gif tif tiff dng cr2 cr3 nef arw raf orf rw2 mp4 mov mkv webm 3gp avi".split(
    " ",
  ),
);

/** For the file picker's `accept`. */
export const ACCEPT = [...TYPES, ...[...EXTENSIONS].map((e) => `.${e}`)].join();

export function accepted(file: {
  readonly name: string;
  readonly type: string;
}): boolean {
  if (file.type !== "" && file.type !== "application/octet-stream")
    return TYPES.has(file.type);
  const dot = file.name.lastIndexOf(".");
  return dot >= 0 && EXTENSIONS.has(file.name.slice(dot + 1).toLowerCase());
}

const FOLDER = "Uploaded to Photos";
/** As many names as the share import tries. */
const NAMES = 50;
export const NAME_CONFLICT = "urn:stube:problem:files:name-conflict";

export type Destination =
  | { readonly folder: string }
  /** The home space itself is shared: nothing goes there until the person says so. */
  | "shared_home"
  | "no_home";

interface Page {
  readonly items: readonly unknown[];
  readonly next_cursor?: string | null;
}

/** Whether a share or a link grants anything on `object` itself. */
export async function granted(
  api: ApiAccess,
  object: string,
  signal: AbortSignal,
): Promise<boolean> {
  for (const route of ["shares", "share-links"]) {
    let cursor: string | null = null;
    do {
      const query = new URLSearchParams({ object });
      if (cursor) query.set("cursor", cursor);
      const response = await send(api, `/api/v1/${route}?${query.toString()}`, {
        signal,
      });
      const page = (await response.json()) as Page;
      if (page.items.length > 0) return true;
      cursor = page.next_cursor ?? null;
    } while (cursor);
  }
  return false;
}

/** The new folder's id, or the id of what already has the name. */
async function claim(
  api: ApiAccess,
  parent: string,
  name: string,
  signal: AbortSignal,
): Promise<{ id: string; fresh: boolean }> {
  try {
    const response = await send(api, "/api/files/v1/folders", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ parent, name }),
      signal,
    });
    return { ...((await response.json()) as { id: string }), fresh: true };
  } catch (error) {
    const existing: unknown =
      error instanceof ProblemError && error.type === NAME_CONFLICT
        ? error.extensions["existing"]
        : undefined;
    if (typeof existing !== "string") throw error;
    return { id: existing, fresh: false };
  }
}

/** The root of the person's home space; a guest may have none. */
export async function homeRoot(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<string | undefined> {
  const spaces = (await (
    await send(api, "/api/files/v1/spaces", { signal })
  ).json()) as { items: readonly { kind: string; root: string }[] };
  return spaces.items.find((space) => space.kind === "home")?.root;
}

/**
 * Whether the session still answers for `household`, the one the page was loaded in: another tab
 * may have switched it since.
 */
export async function inSessionHousehold(
  api: ApiAccess,
  household: string,
  signal: AbortSignal,
): Promise<boolean> {
  let cursor: string | null = null;
  do {
    const query = cursor ? `?${new URLSearchParams({ cursor }).toString()}` : "";
    const page = (await (
      await send(api, `/api/v1/me/households${query}`, { signal })
    ).json()) as {
      items: readonly { id: string; current: boolean }[];
      next_cursor?: string | null;
    };
    const current = page.items.find((item) => item.current);
    if (current) return current.id === household;
    cursor = page.next_cursor ?? null;
  } while (cursor);
  return false;
}

/**
 * Asked at the start of every batch. `acknowledged` is the person's "Upload anyway" for a shared
 * home space. A check that cannot be completed throws.
 */
export async function findDestination(
  api: ApiAccess,
  { acknowledged, signal }: { acknowledged: boolean; signal: AbortSignal },
): Promise<Destination> {
  const root = await homeRoot(api, signal);
  if (!root) return "no_home";
  // A grant on the root reaches every folder below it, so no other name helps.
  const sharedHome = await granted(api, root, signal);
  if (sharedHome && !acknowledged) return "shared_home";
  for (let n = 1; n <= NAMES; n += 1) {
    const name = n === 1 ? FOLDER : `${FOLDER} (${String(n)})`;
    const { id, fresh } = await claim(api, root, name, signal);
    if (!id.startsWith("stube:files:folder:")) continue;
    if (fresh || !(await granted(api, id, signal))) return { folder: id };
  }
  throw new ProblemError(
    {
      type: "about:blank",
      title: "No private folder could be made for your uploads",
      status: 409,
    },
    new Response(null, { status: 409 }),
  );
}
