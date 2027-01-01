/**
 * A Markdown note as a tree of the few parts Files shows (notes-daily-use design D2). Nothing here
 * becomes HTML: `NoteView.svelte` has one fixed element for each part, and what has none stays text
 * as typed. Runs in `note.worker.ts`, since a small note can keep a parser busy for minutes.
 */
import type {
  Definition,
  ListItem,
  Nodes,
  Parents,
  PhrasingContent,
} from "mdast";
import { fromMarkdown } from "mdast-util-from-markdown";
import { gfmFromMarkdown } from "mdast-util-gfm";
import { gfm } from "micromark-extension-gfm";
import { type NoteLink, marks } from "./note-marks.ts";
import { type PathLink, addressOf, decode, pathOf } from "./address.ts";

/** Parts that only hold other parts, named by their element. */
export type Holder =
  | "p"
  | "h2"
  | "h3"
  | "h4"
  | "h5"
  | "h6"
  | "ul"
  | "blockquote"
  | "em"
  | "strong"
  | "del"
  | "div";

export type NotePart =
  | { readonly is: Holder; readonly parts: readonly NotePart[] }
  | {
      readonly is: "ol";
      readonly start: number;
      readonly parts: readonly NotePart[];
    }
  /** `done` is null for an item without a checkbox. `at` is where its sign stands in the source. */
  | {
      readonly is: "li";
      readonly done: boolean | null;
      readonly at?: number;
      readonly parts: readonly NotePart[];
    }
  /** `plain` when the first row is not known to name the columns. */
  | {
      readonly is: "table";
      readonly plain?: true;
      readonly rows: readonly (readonly NoteCell[])[];
    }
  /** `target` is said behind the words unless they are the address themselves. */
  | {
      readonly is: "a";
      readonly href: string;
      readonly target: string | null;
      readonly parts: readonly NotePart[];
    }
  /** A link to another note, by its name; `NoteView` says what it leads to. */
  | { readonly is: "note"; readonly link: NoteLink }
  /** An ordinary link to a file beside the note, or to a place in it. */
  | {
      readonly is: "path";
      readonly to: PathLink | NoteLink;
      readonly parts: readonly NotePart[];
    }
  /** A `#tag`, without the sign. */
  | { readonly is: "tag"; readonly tag: string }
  /** A picture beside the note, by its relative address. */
  | { readonly is: "picture"; readonly path: string; readonly words: string }
  | { readonly is: "text"; readonly text: string }
  | { readonly is: "code"; readonly text: string }
  | { readonly is: "pre"; readonly text: string }
  | { readonly is: "hr" }
  | { readonly is: "br" };

export interface NoteCell {
  readonly align: "left" | "right" | "center" | null;
  readonly parts: readonly NotePart[];
}

const MOST_DEEP = 100;
/** More parts than this would hold up the page that draws them. */
const MOST_PARTS = 20_000;
/** Characters that open or close a part. The parser needs seconds for more, to end over a limit. */
const MOST_MARKS = 40_000;
const MARKS = /[*_`~[<|]|^[ \t]*[-+>]/gm;
/** A line that opens more than `MOST_DEEP` quotes and lists, which can take the parser minutes. */
const TOO_DEEP = new RegExp(
  `^(?:[ \\t]*(?:>|(?:[-+*]|\\d{1,9}[.)])[ \\t])){${String(MOST_DEEP + 1)}}`,
  "m",
);

class TooMuch extends Error {}

/** The parts of `source`, or null when it is nested too deeply or has too many. */
export function parseNote(source: string): NotePart[] | null {
  const properties =
    /^\uFEFF?---\r?\n([\w -]+:[^]*?)\r?\n(?:---|\.\.\.)[ \t]*(?:\r?\n|$)/.exec(
      source,
    );
  // The parser leaves a byte order mark out of its places.
  const from = properties?.[0].length ?? (source.startsWith("\uFEFF") ? 1 : 0);
  const text = source.slice(from);
  if (TOO_DEEP.test(text) || (text.match(MARKS)?.length ?? 0) > MOST_MARKS)
    return null;
  try {
    const parts = convert(text, from);
    return properties
      ? [{ is: "pre", text: properties[1] ?? "" }, ...parts]
      : parts;
  } catch (error) {
    // Deep nesting ends the parser's own stack before there is a tree to measure.
    if (error instanceof TooMuch || error instanceof RangeError) return null;
    throw error;
  }
}

/** `from` is how much of the note stands before `source`. */
function convert(source: string, from: number): NotePart[] {
  const root = fromMarkdown(source, {
    extensions: [gfm()],
    mdastExtensions: [gfmFromMarkdown()],
  });
  const targets = new Map<string, Definition>();
  let count = 0;

  const typed = (node: Nodes): string =>
    source.slice(node.position?.start.offset, node.position?.end.offset);

  /** The sign between the brackets that begin an item, when it is one that can be changed. */
  const signOf = (item: ListItem): { at?: number } => {
    const start = item.position?.start.offset;
    if (typeof item.checked !== "boolean" || start === undefined) return {};
    const begin = /^[-+*\d.)>\s]*\[(?=[ \txX]\]\s)/.exec(
      source.slice(start, item.position?.end.offset),
    );
    return begin ? { at: from + start + begin[0].length } : {};
  };

  const inside = (
    node: Parents,
    depth: number,
    linked: boolean,
  ): NotePart[] => {
    if (depth > MOST_DEEP) throw new TooMuch();
    return (node.children as Nodes[]).flatMap((child) => {
      if (++count > MOST_PARTS) throw new TooMuch();
      return part(child, depth + 1, linked);
    });
  };

  function link(
    node: Nodes,
    url: string | undefined,
    parts: NotePart[],
    words: string,
    linked: boolean,
  ): NotePart[] {
    // A link in a link would end the outer one early.
    if (linked) return parts;
    const found = url === undefined ? "unsafe" : addressOf(url);
    if (found === "unsafe") return [{ is: "text", text: typed(node) }];
    if (found === "relative") {
      const to =
        url !== undefined && !node.type.startsWith("image") && pathOf(url);
      return to ? [{ is: "path", to, parts }] : parts;
    }
    const target = plain(words) === plain(found.href) ? null : found.says;
    return [{ is: "a", href: found.href, target, parts }];
  }

  function picture(
    node: Nodes,
    url: string | undefined,
    alt: string | null | undefined,
    linked: boolean,
  ): NotePart[] {
    const said = alt?.trim() ?? "";
    const words = said === "" ? "Picture" : said;
    const path =
      url !== undefined &&
      addressOf(url) === "relative" &&
      decode(url.replace(/[?#].*$/, ""));
    if (path && !linked) return [{ is: "picture", path, words }];
    return link(node, url, [{ is: "text", text: words }], words, linked);
  }

  function part(node: Nodes, depth: number, linked: boolean): NotePart[] {
    const hold = (is: Holder): NotePart[] => [
      { is, parts: inside(node as Parents, depth, linked) },
    ];
    switch (node.type) {
      case "paragraph":
        return hold("p");
      // The page has its own title, so the note's first level is the second.
      case "heading":
        return hold(`h${String(Math.min(6, node.depth + 1))}` as Holder);
      case "blockquote":
        return hold("blockquote");
      case "emphasis":
        return hold("em");
      case "strong":
        return hold("strong");
      case "delete":
        return hold("del");
      case "list":
        return node.ordered
          ? [
              {
                is: "ol",
                start: node.start ?? 1,
                parts: inside(node, depth, linked),
              },
            ]
          : hold("ul");
      case "listItem":
        return [
          {
            is: "li",
            done: node.checked ?? null,
            ...signOf(node),
            parts: inside(node, depth, linked),
          },
        ];
      case "table":
        return [
          {
            is: "table",
            rows: node.children.map((row) =>
              row.children.map((cell, at) => ({
                align: node.align?.[at] ?? null,
                parts: inside(cell, depth, linked),
              })),
            ),
          },
        ];
      case "text":
        // A link in a link stays text, as above.
        if (linked) return [{ is: "text", text: node.value }];
        return marks(
          node.value,
          typed(node),
          source[(node.position?.start.offset ?? 0) - 1] ?? "",
        ).map((piece) => {
          if (++count > MOST_PARTS) throw new TooMuch();
          if (typeof piece === "string") return { is: "text", text: piece };
          return "tag" in piece
            ? { is: "tag", tag: piece.tag }
            : { is: "note", link: piece };
        });
      case "inlineCode":
        return [{ is: "code", text: node.value }];
      case "code":
        return [{ is: "pre", text: node.value }];
      case "break":
        return [{ is: "br" }];
      case "thematicBreak":
        return [{ is: "hr" }];
      case "link":
        return link(
          node,
          node.url,
          inside(node, depth, true),
          wordsOf(node.children),
          linked,
        );
      case "linkReference":
        return link(
          node,
          targets.get(node.identifier)?.url,
          inside(node, depth, true),
          wordsOf(node.children),
          linked,
        );
      case "image":
        return picture(node, node.url, node.alt, linked);
      case "imageReference":
        return picture(
          node,
          targets.get(node.identifier)?.url,
          node.alt,
          linked,
        );
      case "footnoteReference":
        return [{ is: "text", text: `[${node.label ?? node.identifier}]` }];
      case "footnoteDefinition":
        return [
          {
            is: "div",
            parts: [
              { is: "text", text: `[${node.label ?? node.identifier}] ` },
              ...inside(node, depth, linked),
            ],
          },
        ];
      // Where a link named here leads is said at the link.
      case "definition":
        return [];
      // HTML, and whatever a later parser adds, as typed.
      default:
        return [{ is: depth <= 2 ? "pre" : "text", text: typed(node) }];
    }
  }

  const find = (nodes: readonly Nodes[], depth: number): void => {
    if (depth > MOST_DEEP) throw new TooMuch();
    for (const node of nodes) {
      // The first of two with one name counts.
      if (node.type === "definition" && !targets.has(node.identifier))
        targets.set(node.identifier, node);
      if ("children" in node) find(node.children, depth + 1);
    }
  };
  find(root.children, 0);
  return inside(root, 0, false);
}

const wordsOf = (nodes: readonly PhrasingContent[]): string =>
  nodes.map((node) => ("value" in node ? node.value : "")).join("");

/** An address without what a reader leaves out when they write it. */
const plain = (address: string): string =>
  address
    .trim()
    .replace(/^(?:https?:\/\/|mailto:|tel:)/i, "")
    .replace(/\/$/, "");
