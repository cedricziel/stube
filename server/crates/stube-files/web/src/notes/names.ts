/** The file name of a new note, taken from its first line with text (notes-app D7). */

const LONGEST = 80;
/** The server allows 255; this leaves room for a number and the ending. */
const LONGEST_BYTES = 240;

/** What a line says, without the signs that format it. */
const plain = (line: string): string =>
  line
    // A picture says nothing that names a note.
    .replace(
      /!\[\[[^\]|]+\.(?:png|jpe?g|gif|webp|avif|hei[cf])(?:\|[^\]]*)?\]\]/gi,
      "",
    )
    .replace(
      /^\s*(?:>\s*)*(?:#{1,6}(?=\s|$)|[-*+](?=\s|$)|\d{1,9}[.)](?=\s|$))?\s*(?:\[[ xX]\](?=\s|$))?/,
      "",
    )
    .replace(
      /!?\[\[([^\]|]+)(?:\|([^\]]+))?\]\]/g,
      (_, name: string, text?: string) => text ?? name,
    )
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/(\*\*|__|~~|[*`])(?=\S)(.+?)(?<=\S)\1/g, "$2")
    .replace(/#+\s*$/, "");

/** What begins something else than words: an item, a quote, a table, code or a rule. */
const OTHER =
  /^(?:(?:[-*+]|\d{1,9}[.)])(?:\s|$)|>|\||```|~~~|([-*_])(?:[ \t]*\1){2,}[ \t]*$)/;

/**
 * The line a note begins with, below its properties: what it says, whether it is a heading, and
 * whether it is a paragraph of its own. Unset when it is neither a heading nor words.
 */
export function firstLine(text: string):
  | {
      readonly says: string;
      readonly heading: boolean;
      readonly alone: boolean;
    }
  | undefined {
  const top =
    /^\uFEFF?(?:---\r?\n[\w -]+:[^]*?\n(?:---|\.\.\.)[ \t]*(?:\r?\n|$))?/.exec(
      text,
    )?.[0].length ?? 0;
  const found = /^(?:[ \t]*\r?\n)*([ \t]*)(\S.*)(?:\r?\n(.*))?/.exec(
    text.slice(top, top + 4000),
  );
  const [, blanks = "", line = "", next = ""] = found ?? [];
  const says = plain(line).trim();
  // Four blanks make it code.
  if (!says || blanks.length > 3 || blanks.includes("\t") || OTHER.test(line))
    return undefined;
  const heading = /^#{1,6}\s/.test(line) || /^ {0,3}(?:=+|-+)\s*$/.test(next);
  return { says, heading, alone: !next.trim() };
}

/** Signs that some program or system cannot have in a file name, or that end a link to it. */
const FORBIDDEN = /[\\/:*?"<>|[\]#^\p{Cc}]+/gu;

const bytes = (text: string): number => new TextEncoder().encode(text).length;

/** Cut between words, within what a file name can hold. */
function short(text: string): string {
  let cut = "";
  let letters = 0;
  for (const { segment } of new Intl.Segmenter().segment(text)) {
    if ((letters += 1) > LONGEST || bytes(cut + segment) > LONGEST_BYTES) {
      const space = cut.lastIndexOf(" ");
      return space > cut.length / 2 ? cut.slice(0, space) : cut;
    }
    cut += segment;
  }
  return cut;
}

/** The folder of the notes for a day. */
export const DAILY = "Daily";

/** The name of the note for `now`, by the calendar of the person who asks. */
export const dayOf = (now: Date): string =>
  [
    String(now.getFullYear()).padStart(4, "0"),
    String(now.getMonth() + 1).padStart(2, "0"),
    String(now.getDate()).padStart(2, "0"),
  ].join("-");

/** `unnamed` is the name of a note that says nothing yet. */
export function nameOf(text: string, unnamed = "Note"): string {
  for (const line of text.split(/\r?\n/)) {
    const name = short(
      plain(line).replace(FORBIDDEN, " ").replace(/\s+/g, " ").trim(),
    )
      // A dot in front hides a file, and some systems drop one at the end.
      .replace(/^[.\s]+|[.\s]+$/g, "");
    if (/[\p{L}\p{N}\p{S}]/u.test(name)) return `${name}.md`;
  }
  return `${unnamed}.md`;
}
