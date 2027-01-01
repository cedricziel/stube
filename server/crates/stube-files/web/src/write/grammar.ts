/** Markdown as the editor reads it: the same forms as `note-tree.ts`, but in place and while typing. */
import { Language } from "@codemirror/language";
import { commonmarkLanguage } from "@codemirror/lang-markdown";
import { GFM, type InlineParser, MarkdownParser } from "@lezer/markdown";
import type { SyntaxNode } from "@lezer/common";
import { type NoteLink, read, tagOf } from "../note-marks.ts";

/** Signs in one paragraph. The parser needs seconds for a paragraph made of nothing else. */
const MOST_MARKS = 1000;
const MARKS = /[*_`~[\]<|@&:!\\]/g;

// In a table, a `\` stands before the sign that splits the cells.
const LINK =
  /^(!?)\[\[([^[\]|#\n]*?)(?:#([^[\]|\n]*?))?(?:\\?\|([^[\]\n]*))?\]\]/;
const TAG = /^#([\p{Alphabetic}\p{N}\-_][\p{Alphabetic}\p{N}\-_/]*)/u;

/** What `typed` links to, when it is a link between notes. */
export function noteLinkOf(typed: string): NoteLink | undefined {
  const match = LINK.exec(typed);
  return match ? read(match) : undefined;
}

const links: InlineParser = {
  name: "NoteLink",
  before: "Link",
  parse(cx, next, at) {
    const start = next === 33 ? at + 1 : at;
    if (cx.char(start) !== 91 || cx.char(start + 1) !== 91) return -1;
    const found = LINK.exec(cx.slice(at, cx.end));
    return found && read(found)
      ? cx.addElement(cx.elt("NoteLink", at, at + found[0].length))
      : -1;
  },
};

const tags: InlineParser = {
  name: "Tag",
  parse(cx, next, at) {
    if (next !== 35 || (at > cx.offset && !/\s/.test(cx.slice(at - 1, at))))
      return -1;
    const tag = tagOf(TAG.exec(cx.slice(at, cx.end))?.[1] ?? "");
    return tag ? cx.addElement(cx.elt("Tag", at, at + 1 + tag.length)) : -1;
  },
};

const base: unknown = commonmarkLanguage.parser;
if (!(base instanceof MarkdownParser))
  throw new TypeError("not the Markdown parser");
const parser = base.configure([
  GFM,
  { defineNodes: ["NoteLink", "Tag"], parseInline: [links, tags] },
]);
const inline = parser.parseInline.bind(parser);
parser.parseInline = (text, offset) =>
  (text.match(MARKS)?.length ?? 0) > MOST_MARKS ? [] : inline(text, offset);

export const markdown = new Language(
  commonmarkLanguage.data,
  parser,
  [],
  "markdown",
);

/** Whether `node` stands in the words of a link, where a link or a tag is only its words. */
export function inLink(node: SyntaxNode): boolean {
  for (let above = node.parent; above; above = above.parent)
    if (above.name === "Link" && above.getChild("URL")) return true;
  return false;
}

/** The length of the properties at the top, which are no Markdown. */
export function propertiesOf(lines: Iterable<string>): number {
  let length = 0;
  let count = 0;
  for (const line of lines) {
    if (count === 0 ? line !== "---" : count === 1 && !/^[\w -]+:/.test(line))
      return 0;
    length += line.length + 1;
    if (count > 0 && /^(?:---|\.\.\.)[ \t]*$/.test(line)) return length - 1;
    if (++count > MOST_MARKS) return 0;
  }
  return 0;
}
