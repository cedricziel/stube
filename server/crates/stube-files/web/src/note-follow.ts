/** Following a `[[link]]` in Files, where the notebook of a note is not loaded (notes-app D4). */
import type { ApiAccess } from "@stube/sdk";
import { type FileNode, getNode, listChildren } from "./api.ts";
import type { NoteLink } from "./note-marks.ts";
import { listNotebooks, listNotes } from "./notes/api.ts";
import { Tree } from "./notes/tree.ts";

/** The notebook that `folder` is or is in, among the folders the reader may see. */
async function notebookOf(
  api: ApiAccess,
  folder: string,
  signal: AbortSignal,
): Promise<string | undefined> {
  const books = new Set((await listNotebooks(api, signal)).map((book) => book.id));
  if (!books.size) return undefined;
  let at: string | null | undefined = folder;
  while (at) {
    if (books.has(at)) return at;
    at = (await getNode(api, at, signal)).parent;
  }
  return undefined;
}

/** The note that `link` in `note` names: in its notebook, or else in its folder. */
export async function target(
  api: ApiAccess,
  note: FileNode,
  link: NoteLink,
  signal: AbortSignal,
): Promise<string | undefined> {
  const folder = note.parent;
  if (!folder) return undefined;
  const book = await notebookOf(api, folder, signal);
  const entries = book
    ? (await listNotes(api, book, signal)).entries
    : (await listChildren(api, folder, signal)).items
        .filter((item) => item.kind === "file" && /\.(?:md|markdown)$/i.test(item.name))
        .map(({ id, name, kind, modified_at }) => ({ id, name, kind, modified_at, parent: folder }));
  return new Tree(book ?? folder, entries).resolve(link.name, folder)?.id;
}
