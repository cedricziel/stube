/** Where an ordinary link in a note leads: `[the recipe](../Recipes/Bread.md#Oven)`. */
import type { ApiAccess } from "@stube/sdk";
import { type PathLink, lastOf } from "./address.ts";
import { type FileNode, childrenNamed } from "./api.ts";
import { titleOf } from "./notes/tree.ts";
import type { NoteTexts } from "./texts/note-en.ts";

/**
 * The file at `path` that the person may see. `above` are the folders of the note, the nearest
 * first, up to the one a link must not lead out of. The path is read as a rename and a move read
 * it (`note_marks::leads`), so that no link opens another note than the one they keep.
 */
export async function fileAt(
  api: ApiAccess,
  path: string,
  above: readonly string[],
  signal: AbortSignal,
): Promise<FileNode | "outside" | undefined> {
  if (path.startsWith("/")) return "outside";
  const folders = [...above].reverse();
  const names: string[] = [];
  for (const part of path.split("/")) {
    if (part === "" || part === ".") continue;
    if (part !== "..") names.push(part);
    else if (names.pop() === undefined) {
      folders.pop();
      if (!folders.length) return "outside";
    }
  }
  let place = folders.at(-1);
  let found: FileNode | undefined;
  for (const [at, name] of names.entries()) {
    if (place === undefined) return undefined;
    const wanted = at === names.length - 1 ? "file" : "folder";
    found = (await childrenNamed(api, place, name, signal)).find(
      ({ kind }) => kind === wanted,
    );
    place = found?.id;
  }
  return found;
}

/** What a link says that opens nothing. It never tells a hidden file from a missing one. */
export function unopened(
  { path }: PathLink,
  found: "outside" | undefined,
  within: "notebook" | "folder",
  t: NoteTexts["links"],
): string {
  if (found) return within === "notebook" ? t.outsideBook : t.outsideFolder;
  const name = lastOf(path);
  const title = titleOf(name);
  return title === name ? t.noFile(title) : t.noNote(title);
}
