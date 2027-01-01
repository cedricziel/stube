/** Following a link between notes in Files, where the notebook of a note is not loaded (notes-app D4). */
import { type ApiAccess, ProblemError } from "@stube/sdk";
import type { PathLink } from "./address.ts";
import { type FileNode, childrenNamed, getPath } from "./api.ts";
import { fileAt, unopened } from "./file-at.ts";
import type { NoteLink } from "./note-marks.ts";
import { listNotebooks, listNotes } from "./notes/api.ts";
import { Tree, titleOf } from "./notes/tree.ts";
import type { NoteTexts } from "./texts/note-en.ts";

/** The notebooks the reader may open: none for a guest with a share link. */
async function notebooks(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<ReadonlySet<string>> {
  try {
    return new Set((await listNotebooks(api, signal)).map((book) => book.id));
  } catch (error) {
    if (error instanceof ProblemError && error.status === 403) return new Set();
    throw error;
  }
}

/** The notes of a folder that `[[name]]` can mean; without a notebook nothing is known of others. */
export async function named(
  api: ApiAccess,
  folder: string,
  name: string,
  signal: AbortSignal,
): Promise<readonly FileNode[]> {
  const [last, ...folders] = name
    .split("/")
    .map((part) => part.trim())
    .filter(Boolean);
  if (last === undefined || folders.length > 0) return [];
  const title = titleOf(last);
  const found = await Promise.all(
    [".md", ".markdown"].map((ending) =>
      childrenNamed(api, folder, title + ending, signal),
    ),
  );
  return found.flat().filter(({ kind }) => kind === "file");
}

/** The file that `link` in `note` names, in its notebook or else in its folder, or why none opens. */
export async function target(
  api: ApiAccess,
  note: FileNode,
  link: NoteLink | PathLink,
  { links }: NoteTexts,
  signal: AbortSignal,
): Promise<{ readonly id: string } | { readonly says: string }> {
  const [books, path] = await Promise.all([
    notebooks(api, signal),
    // Only the folders the reader may see: of a shared folder, none of those above it.
    getPath(api, note.id, signal),
  ]);
  const above = path.map((folder) => folder.id).reverse();
  const folder = above[0];
  const book = above.find((id) => books.has(id));
  if ("path" in link) {
    const within = above.slice(
      0,
      book === undefined ? 1 : above.indexOf(book) + 1,
    );
    const found =
      folder === undefined
        ? undefined
        : await fileAt(api, link.path, within, signal);
    return typeof found === "object"
      ? found
      : {
          says: unopened(
            link,
            found,
            book === undefined ? "folder" : "notebook",
            links,
          ),
        };
  }
  // The same words for a note that is missing and for one the person may not see.
  const missing = { says: links.noNote(link.name) };
  if (!folder) return missing;
  const entries = book
    ? (await listNotes(api, book, signal)).entries
    : (await named(api, folder, link.name, signal)).map(
        ({ id, name, kind, modified_at }) => ({
          id,
          name,
          kind,
          modified_at,
          parent: folder,
        }),
      );
  return (
    new Tree(book ?? folder, entries).resolve(link.name, folder) ?? missing
  );
}
