/**
 * The text of a DOCX or ODT letter (files-open-known-types design D3), drawn with the parts of a
 * note. Another person wrote it, so an address in it stays text and nothing here makes a link.
 */
import type { ApiAccess } from "@stube/sdk";
import { type FileNode, pathId } from "./api.ts";
import type { Holder, NotePart } from "./note-tree.ts";
import { madeByServer } from "./previews.ts";

export type LetterBlock =
  | { readonly kind: "heading" | "item"; readonly level: number; readonly text: string }
  | { readonly kind: "paragraph"; readonly text: string }
  | { readonly kind: "table"; readonly rows: readonly (readonly string[])[] };

export interface Letter {
  readonly parts: readonly NotePart[];
  /** The document goes on after the last part. */
  readonly cut: boolean;
}

/** More paragraphs and cells than this would hold up the page that draws them. */
const MOST_PARTS = 20_000;

/** The text of `file`, asked for until it is there; null when the server has none. */
export async function readLetter(api: ApiAccess, file: FileNode, signal: AbortSignal): Promise<Letter | null> {
  const response = await madeByServer(api, `/api/files/v1/files/${pathId(file.id)}/text`, signal);
  if (!response) return null;
  const { blocks, truncated } = (await response.json()) as { blocks: LetterBlock[]; truncated: boolean };
  return blocks.length > 0 ? letterOf(blocks, truncated) : null;
}

const said = (text: string): NotePart[] => [{ is: "text", text }];

export function letterOf(blocks: readonly LetterBlock[], truncated: boolean): Letter {
  const parts: NotePart[] = [];
  /** The lists that are open, outermost first, each with the inside of its last item. */
  let lists: { level: number; items: NotePart[]; last: NotePart[] }[] = [];
  let count = 0;
  for (const block of blocks) {
    count += block.kind === "table" ? block.rows.reduce((cells, row) => cells + row.length + 1, 0) : 1;
    if (count > MOST_PARTS) return { parts, cut: true };
    if (block.kind === "item") {
      lists = lists.filter(({ level }) => level <= block.level);
      let list = lists.at(-1);
      if (list?.level !== block.level) {
        const items: NotePart[] = [];
        (list?.last ?? parts).push({ is: "ul", parts: items });
        list = { level: block.level, items, last: [] };
        lists.push(list);
      }
      list.last = [{ is: "p", parts: said(block.text) }];
      list.items.push({ is: "li", done: null, parts: list.last });
      continue;
    }
    lists = [];
    if (block.kind === "table")
      parts.push({
        is: "table",
        plain: true,
        rows: block.rows.map((row) => row.map((cell) => ({ align: null, parts: said(cell) }))),
      });
    // The page has its own title, so the letter's first level is the second.
    else if (block.kind === "heading")
      parts.push({ is: `h${String(Math.min(6, block.level + 1))}` as Holder, parts: said(block.text) });
    else parts.push({ is: "p", parts: said(block.text) });
  }
  return { parts, cut: truncated };
}
