/**
 * The text of an office document (files-open-known-types design D3): a letter or slides with the
 * parts of a note, a workbook and a CSV file as tables. Another person wrote it, so an address in
 * it stays text and nothing here makes a link.
 */
import type { ApiAccess } from "@stube/sdk";
import type { TableColumn } from "@stube/ui";
import { type FileNode, pathId } from "./api.ts";
import type { Schemas } from "./client.ts";
import type { Holder, NotePart } from "./note-tree.ts";
import { isWorkbook } from "./open.ts";
import { madeByServer } from "./previews.ts";

export type LetterBlock = Schemas["FilesDocumentBlock"];

export interface Letter {
  readonly parts: readonly NotePart[];
  /** The tables that a workbook or a CSV file has instead of parts. */
  readonly sheets?: readonly Sheet[];
  /** What the text is without, said above it. */
  readonly without?: "layout" | "formulas";
  /** The document goes on after the last part. */
  readonly cut: boolean;
}

export interface Sheet {
  readonly name: string;
  readonly columns: readonly TableColumn<SheetRow>[];
  readonly rows: readonly SheetRow[];
}

export interface SheetRow {
  readonly id: string;
  readonly cells: readonly string[];
}

/** More paragraphs and cells than this would hold up the page that draws them. */
const MOST_PARTS = 20_000;

/** The text of `file`, asked for until it is there; null when the server has none. */
export async function readLetter(
  api: ApiAccess,
  file: FileNode,
  signal: AbortSignal,
): Promise<Letter | null> {
  const response = await madeByServer(
    api,
    // eslint-disable-next-line stube/generated-client -- asked for again until it is there
    `/api/files/v1/files/${pathId(file.id)}/text`,
    signal,
  );
  if (!response) return null;
  const { blocks, truncated } =
    (await response.json()) as Schemas["FilesDocumentText"];
  if (blocks.length === 0) return null;
  return isWorkbook(file)
    ? workbookOf(blocks, truncated)
    : letterOf(blocks, truncated);
}

const said = (text: string): NotePart[] => [{ is: "text", text }];

export function letterOf(
  blocks: readonly LetterBlock[],
  truncated: boolean,
): Letter {
  const parts: NotePart[] = [];
  /** The lists that are open, outermost first, each with the inside of its last item. */
  let lists: { level: number; items: NotePart[]; last: NotePart[] }[] = [];
  let count = 0;
  for (const block of blocks) {
    count +=
      block.kind === "table"
        ? block.rows.reduce((cells, row) => cells + row.length + 1, 0)
        : 1;
    if (count > MOST_PARTS) return { parts, cut: true, without: "layout" };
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
        rows: block.rows.map((row) =>
          row.map((cell) => ({ align: null, parts: said(cell) })),
        ),
      });
    // The page has its own title, so the letter's first level is the second.
    else if (block.kind === "heading")
      parts.push({
        is: `h${String(Math.min(6, block.level + 1))}` as Holder,
        parts: said(block.text),
      });
    else parts.push({ is: "p", parts: said(block.text) });
  }
  return { parts, cut: truncated, without: "layout" };
}

/** The sheets of a workbook, which come as a name and a table each. */
export function workbookOf(
  blocks: readonly LetterBlock[],
  truncated: boolean,
): Letter {
  const sheets: Sheet[] = [];
  let left = MOST_PARTS;
  let cut = truncated;
  let name: string | null = null;
  const close = () => {
    if (name !== null) sheets.push({ name, columns: [], rows: [] });
    name = null;
  };
  for (const block of blocks) {
    if (block.kind !== "table") {
      close();
      name = block.text;
      continue;
    }
    const { sheet, used } = sheetOf(name ?? "", block.rows, left);
    name = null;
    left -= used;
    if (sheet.rows.length > 0) sheets.push(sheet);
    if (used < cellsOf(block.rows)) {
      cut = true;
      break;
    }
  }
  // After a cut, nobody knows what the last sheet holds.
  if (!cut) close();
  return { parts: [], sheets, cut, without: "formulas" };
}

const widthOf = (rows: readonly (readonly string[])[]): number =>
  rows.reduce((width, row) => Math.max(width, row.length), 0);
/** The cells a table draws: every row is as wide as the widest. */
const cellsOf = (rows: readonly (readonly string[])[]): number =>
  widthOf(rows) * rows.length;

const NUMBER = /^[-+]?[\d.,'\s]*\d[\d.,'\s]*[%€$£]?$/;

/** The first `left` cells of `rows` as a table, in whole rows. */
function sheetOf(
  name: string,
  rows: readonly (readonly string[])[],
  left: number,
): { sheet: Sheet; used: number } {
  const width = widthOf(rows);
  const shown = rows.slice(0, Math.floor(left / Math.max(1, width)));
  const [first] = shown;
  // Only a row that says something for each column can name them.
  const names =
    shown.length > 1 &&
    first?.length === width &&
    first.every((cell) => cell.trim() !== "" && !NUMBER.test(cell.trim()))
      ? first
      : null;
  const body = names ? shown.slice(1) : shown;
  const columns = Array.from(
    { length: width },
    (_, at): TableColumn<SheetRow> => {
      const cells = body
        .map((row) => row[at]?.trim() ?? "")
        .filter((cell) => cell !== "");
      return {
        id: String(at),
        header: names?.[at] ?? letters(at),
        sortable: false,
        align:
          cells.length > 0 && cells.every((cell) => NUMBER.test(cell))
            ? "end"
            : "start",
        render: (row) => row.cells[at] ?? "",
      };
    },
  );
  return {
    sheet: {
      name,
      columns,
      rows: body.map((cells, at) => ({ id: String(at), cells })),
    },
    used: shown.length * width,
  };
}

/** The name of a column in a spreadsheet: A to Z, then AA. */
const letters = (at: number): string =>
  (at >= 26 ? letters(Math.floor(at / 26) - 1) : "") +
  String.fromCharCode(65 + (at % 26));

/**
 * The text of a CSV file. Office programs also write UTF-16, which starts with a mark, and
 * Windows-1252, which is hardly ever valid UTF-8 once it holds an umlaut.
 */
export function decoded(bytes: ArrayBuffer): string {
  const [first, second] = new Uint8Array(bytes);
  if (first === 0xff && second === 0xfe)
    return new TextDecoder("utf-16le").decode(bytes);
  if (first === 0xfe && second === 0xff)
    return new TextDecoder("utf-16be").decode(bytes);
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return new TextDecoder("windows-1252").decode(bytes);
  }
}

/** The table in a CSV or TSV file (RFC 4180), or null when it cannot be read as one. */
export function csvOf(source: string, name: string): Letter | null {
  const named = /^\uFEFF?(?:sep=(.)\r?\n)?/.exec(source);
  const text = source.slice(named?.[0].length ?? 0);
  const sign = named?.[1] ?? signIn(text);
  const rows = sign && split(text, sign);
  if (!rows || widthOf(rows) < 2) return null;
  const { sheet, used } = sheetOf(name, rows, MOST_PARTS);
  return sheet.rows.length > 0
    ? { parts: [], sheets: [sheet], cut: used < cellsOf(rows) }
    : null;
}

/** The sign between the values: the one that gives most of the first rows the same width. */
function signIn(text: string): string | null {
  let best = null;
  let most = 0;
  for (const sign of [";", "\t", ","]) {
    const rows = split(text, sign, 100) ?? [];
    const widths = new Map<number, number>();
    for (const { length } of rows)
      if (length > 1) widths.set(length, (widths.get(length) ?? 0) + 1);
    const same = Math.max(0, ...widths.values());
    if (same > most && same * 2 >= rows.length) [best, most] = [sign, same];
  }
  return best;
}

/** The first `most` rows, without empty lines; null when a quote is out of place. */
function split(text: string, sign: string, most = Infinity): string[][] | null {
  const rows: string[][] = [];
  let row: string[] = [];
  let at = 0;
  while (at < text.length && rows.length < most) {
    let value: string;
    if (text[at] === '"') {
      let end = text.indexOf('"', at + 1);
      while (end >= 0 && text[end + 1] === '"')
        end = text.indexOf('"', end + 2);
      if (end < 0) return null;
      value = text.slice(at + 1, end).replaceAll('""', '"');
      at = end + 1;
    } else {
      const start = at;
      while (
        at < text.length &&
        text[at] !== sign &&
        text[at] !== "\n" &&
        text[at] !== "\r"
      )
        at += 1;
      value = text.slice(start, at);
    }
    row.push(value);
    if (text[at] === sign) {
      at += 1;
      if (at < text.length) continue;
      row.push("");
    } else if (text[at] === "\r" || text[at] === "\n")
      at += text.startsWith("\r\n", at) ? 2 : 1;
    else if (at < text.length) return null;
    if (row.some((cell) => cell !== "")) rows.push(row);
    row = [];
  }
  return rows;
}
