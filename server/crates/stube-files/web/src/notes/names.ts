/** The file name of a new note, taken from its first line with text (notes-app D7). */

const LONGEST = 80;
/** The server allows 255; this leaves room for a number and the ending. */
const LONGEST_BYTES = 240;

/** What a line says, without the signs that format it. */
const plain = (line: string): string =>
  line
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

export function nameOf(text: string): string {
  for (const line of text.split(/\r?\n/)) {
    const name = short(
      plain(line).replace(FORBIDDEN, " ").replace(/\s+/g, " ").trim(),
    )
      // A dot in front hides a file, and some systems drop one at the end.
      .replace(/^[.\s]+|[.\s]+$/g, "");
    if (/[\p{L}\p{N}\p{S}]/u.test(name)) return `${name}.md`;
  }
  return "Note.md";
}
