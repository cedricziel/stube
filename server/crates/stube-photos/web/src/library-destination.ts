/**
 * The private folders an exported library goes to (change `photos-library-import`, design D8).
 * Files itself refuses a create when anyone but the owner can see its place.
 */
import { type ApiAccess, ProblemError } from "@stube/sdk";
import { clientOf, type Schemas } from "./client.ts";
import { NAME_CONFLICT } from "./upload-destination.ts";

const FOLDER = "Imported library";
const NAMES = 50;

/** A folder and the content hash of each file in it, by `nameKey`. */
export interface Folder {
  readonly id: string;
  readonly names: Map<string, string | null>;
}

/** The place can be seen by someone else, so nothing goes there. */
export class NotPrivate extends Error {}

const CSRF = "urn:stube:problem:web:csrf-failed";
/** The page's session is over; signing in elsewhere starts another one that this page cannot use. */
export const isSignedOut = (error: unknown): boolean =>
  error instanceof ProblemError &&
  (error.status === 401 || error.type === CSRF);

export const uuid = (id: string): string => id.slice(id.lastIndexOf(":") + 1);

/** Files compares names without case. */
export const nameKey = (name: string): string => name.normalize().toLowerCase();

const withoutExtension = (name: string): string =>
  name.replace(/(?<=.)\.[^.]*$/, "");

/**
 * The hashes of the XMP files that Photos may read for the picture `name`, under either of its
 * names; null for one that Files knows no hash of.
 */
export function xmpBeside(
  folder: Folder,
  name: string,
): readonly (string | null)[] {
  const keys = new Set([
    nameKey(`${name}.xmp`),
    nameKey(`${withoutExtension(name)}.xmp`),
  ]);
  return [...keys].flatMap(
    (key) => folder.names.get(key) ?? (folder.names.has(key) ? [null] : []),
  );
}

/** `name` as Files takes it, with room for a piece of the hash and `.xmp`. */
export function fileName(name: string): string {
  const clean = name
    .normalize()
    .replace(/[\\/\p{Cc}]/gu, "_")
    .trim();
  const dot = clean.lastIndexOf(".");
  const extension = dot > 0 ? clean.slice(dot).slice(0, 20) : "";
  let stem = dot > 0 ? clean.slice(0, dot) : clean;
  const size = (): number => new TextEncoder().encode(stem + extension).length;
  while (size() > 235) stem = Array.from(stem).slice(0, -1).join("");
  return stem + extension === "" || /^\.+$/.test(stem + extension)
    ? "Unnamed"
    : stem + extension;
}

/** Whether only the person can see `folder`. An older server cannot say, which counts as no. */
export async function isPrivate(
  api: ApiAccess,
  folder: string,
  signal: AbortSignal,
): Promise<boolean> {
  try {
    const { response } = await clientOf(api).GET("/api/files/v1/nodes/{id}", {
      params: {
        path: { id: uuid(folder) },
        query: { private_home_only: true },
      },
      signal,
      init: { cache: "no-store" },
    });
    return response.headers.get("stube-private-home") === "true";
  } catch (error) {
    if (
      error instanceof ProblemError &&
      (error.status === 403 || error.status === 404)
    )
      return false;
    throw error;
  }
}

export async function listNames(
  api: ApiAccess,
  folder: string,
  signal: AbortSignal,
): Promise<Map<string, string | null>> {
  const names = new Map<string, string | null>();
  let cursor: string | undefined;
  do {
    const { data }: { data: Schemas["FilesChildren"] } = await clientOf(
      api,
    ).GET("/api/files/v1/folders/{id}/children", {
      params: {
        path: { id: uuid(folder) },
        query: {
          sort: "name",
          order: "asc",
          limit: 200,
          ...(cursor && { cursor }),
        },
      },
      signal,
    });
    for (const { name, blake3, media_type } of data.items) {
      names.set(nameKey(name), blake3);
      // Photos reads XMP by its type as well.
      if (media_type === "application/rdf+xml" && !/\.xmp$/i.test(name))
        names.set(nameKey(`${withoutExtension(name)}.xmp`), blake3);
    }
    cursor = data.next_cursor ?? undefined;
  } while (cursor);
  return names;
}

/** The first of `name`, `name (2)` and so on that is new or is a folder only the person can see. */
export async function privateFolder(
  api: ApiAccess,
  parent: string,
  name: string,
  create: (
    folder: Schemas["FilesNewFolder"],
    signal: AbortSignal,
  ) => Promise<Schemas["FilesNode"]>,
  signal: AbortSignal,
): Promise<Folder> {
  for (let n = 1; n <= NAMES; n += 1) {
    const tried = n === 1 ? name : `${name} (${String(n)})`;
    try {
      const { id } = await create(
        { parent, name: tried, private_home_only: true },
        signal,
      );
      return { id, names: new Map() };
    } catch (error) {
      if (!(error instanceof ProblemError)) throw error;
      if (error.status === 403 && !isSignedOut(error)) throw new NotPrivate();
      const existing = error.extensions["existing"];
      if (error.type !== NAME_CONFLICT || typeof existing !== "string")
        throw error;
      if (
        existing.startsWith("stube:files:folder:") &&
        (await isPrivate(api, existing, signal))
      )
        return { id: existing, names: await listNames(api, existing, signal) };
    }
  }
  throw new NotPrivate();
}

export const importFolder = FOLDER;
