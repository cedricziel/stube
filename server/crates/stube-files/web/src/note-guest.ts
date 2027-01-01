/** Where the links of a note lead for a guest with a share link: to files of the shared folder only. */
import type { ApiAccess } from "@stube/sdk";
import type { PathLink } from "./address.ts";
import { type FileNode, getPath } from "./api.ts";
import { fileAt } from "./file-at.ts";
import { named } from "./note-follow.ts";
import type { NoteLink } from "./note-marks.ts";
import type { NotePart } from "./note-tree.ts";
import { Tree } from "./notes/tree.ts";

export type Link = NoteLink | PathLink;
/** The address in Files that a link opens, by `keyOf`. */
export type Ways = ReadonlyMap<string, string>;

/** Requests for one note: everybody with the link shares one allowance, pictures and downloads too. */
const MOST = 100;
const AT_ONCE = 4;

export const keyOf = (link: Link): string =>
  "path" in link ? `path:${link.path}` : `name:${link.name}`;

/** The links to other files in `parts`, each once, in the order of the note. */
function linksIn(
  parts: readonly NotePart[],
  found = new Map<string, Link>(),
): ReadonlyMap<string, Link> {
  for (const part of parts) {
    const link =
      part.is === "path"
        ? part.to
        : part.is === "note" && !part.link.embed
          ? part.link
          : undefined;
    if (link && ("path" in link || link.name)) found.set(keyOf(link), link);
    if (part.is === "table")
      for (const cell of part.rows.flat()) linksIn(cell.parts, found);
    else if ("parts" in part) linksIn(part.parts, found);
  }
  return found;
}

/** `api` for at most `MOST` requests, and none after the server asked to wait. */
function sparing(api: ApiAccess): {
  readonly api: ApiAccess;
  readonly spent: () => boolean;
} {
  let left = MOST;
  return {
    spent: () => left <= 0,
    api: {
      mediaUrl: (path) => api.mediaUrl(path),
      fetch: async (path, init) => {
        if (left <= 0) throw new Error("no more requests for this note");
        left -= 1;
        const response = await api.fetch(path, init);
        if (response.status === 429) left = 0;
        return response;
      },
    },
  };
}

/** The ways out of `note`; what is missing, hidden or not looked up has none, and nobody is told which. */
export async function waysFrom(
  api: ApiAccess,
  note: FileNode,
  parts: readonly NotePart[],
  signal: AbortSignal,
): Promise<Ways> {
  const ways = new Map<string, string>();
  const links = [...linksIn(parts)];
  // A note shared on its own has no folder the guest may see.
  if (links.length === 0 || !note.parent) return ways;
  const above = (await getPath(api, note.id, signal))
    .map(({ id }) => id)
    .reverse();
  const folder = above[0];
  if (folder === undefined) return ways;

  const few = sparing(api);
  const look = async (
    link: Link,
  ): Promise<{ id: string; parent: string } | undefined> => {
    if ("path" in link) {
      const found = await fileAt(few.api, link.path, above, signal);
      return typeof found === "object"
        ? { id: found.id, parent: found.parent ?? folder }
        : undefined;
    }
    const entries = (await named(few.api, folder, link.name, signal)).map(
      ({ id, name, kind, modified_at }) => ({
        id,
        name,
        kind,
        modified_at,
        parent: folder,
      }),
    );
    const found = new Tree(folder, entries).resolve(link.name, folder);
    return found && { id: found.id, parent: folder };
  };
  const next = links.values();
  await Promise.all(
    Array.from({ length: AT_ONCE }, async () => {
      for (const [key, link] of next) {
        if (few.spent()) return;
        // One that could not be asked for is only its words, as one that is missing.
        const found = await look(link).catch((error: unknown) => {
          if (!signal.aborted) console.error(error);
          return undefined;
        });
        if (found)
          ways.set(
            key,
            `/file/${found.id}?from=${encodeURIComponent(found.parent)}`,
          );
      }
    }),
  );
  return ways;
}
