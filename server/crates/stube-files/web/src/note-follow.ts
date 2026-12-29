/** Following a `[[link]]` in Files, where the notebook of a note is not loaded (notes-app D4). */
import { type ApiAccess, ProblemError } from "@stube/sdk";
import { type FileNode, getPath, listChildren } from "./api.ts";
import type { NoteLink } from "./note-marks.ts";
import { listNotebooks, listNotes } from "./notes/api.ts";
import { Tree } from "./notes/tree.ts";

/** The notebooks the reader may open: none for a guest with a share link. */
async function notebooks(api: ApiAccess, signal: AbortSignal): Promise<ReadonlySet<string>> {
  try {
    return new Set((await listNotebooks(api, signal)).map((book) => book.id));
  } catch (error) {
    if (error instanceof ProblemError && error.status === 403) return new Set();
    throw error;
  }
}

/** The note that `link` in `note` names: in its notebook, or else in its folder. */
export async function target(
  api: ApiAccess,
  note: FileNode,
  link: NoteLink,
  signal: AbortSignal,
): Promise<string | undefined> {
  const [books, path] = await Promise.all([
    notebooks(api, signal),
    // Only the folders the reader may see: of a shared folder, none of those above it.
    getPath(api, note.id, signal),
  ]);
  const above = path.map((folder) => folder.id).reverse();
  const folder = above[0];
  if (!folder) return undefined;
  const book = above.find((id) => books.has(id));
  const entries = book
    ? (await listNotes(api, book, signal)).entries
    : (await listChildren(api, folder, signal)).items
        .filter((item) => item.kind === "file" && /\.(?:md|markdown)$/i.test(item.name))
        .map(({ id, name, kind, modified_at }) => ({ id, name, kind, modified_at, parent: folder }));
  return new Tree(book ?? folder, entries).resolve(link.name, folder)?.id;
}
