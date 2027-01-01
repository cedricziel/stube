/** What a person can ask for while typing: a note, a picture, or something to insert. */
import { syntaxTree } from "@codemirror/language";
import {
  type EditorState,
  EditorSelection,
  type StateCommand,
} from "@codemirror/state";
import type { WriteTexts } from "../texts/write-en.ts";
import { block, insertBlock } from "./commands.ts";

export interface Asked {
  readonly what: "note" | "picture" | "command";
  readonly words: string;
  /** Where the words begin, behind the signs that ask. */
  readonly from: number;
}

/** What the text before the cursor asks for. */
export function askedAt(
  state: EditorState,
  commands: boolean,
): Asked | undefined {
  const { head } = state.selection.main;
  const line = state.doc.lineAt(head);
  const text = line.text.slice(0, head - line.from);
  const link = /(?<!\\)(!?)\[\[([^[\]|#]*)$/.exec(text);
  if (link) {
    const words = link[2] ?? "";
    return {
      what: link[1] ? "picture" : "note",
      words,
      from: head - words.length,
    };
  }
  const command = commands ? /(?:^|\s)\/(\p{L}*)$/u.exec(text)?.[1] : undefined;
  if (
    command === undefined ||
    syntaxTree(state).resolveInner(head, -1).name.includes("Code")
  )
    return undefined;
  return { what: "command", words: command, from: head - command.length };
}

const typed =
  (text: () => string): StateCommand =>
  ({ state, dispatch }) => {
    const insert = text();
    const { from, to } = state.selection.main;
    dispatch(
      state.update({
        changes: { from, to, insert },
        selection: EditorSelection.cursor(from + insert.length),
      }),
    );
    return true;
  };

interface Command {
  readonly title: string;
  /** How it is typed. */
  readonly says?: string;
  readonly command: StateCommand;
  /** What it asks for next. */
  readonly asks?: Asked["what"];
}
const commands = (t: WriteTexts): readonly Command[] => [
  { title: t.heading, says: "##", command: block("heading") },
  { title: t.list, says: "-", command: block("list") },
  { title: t.checkbox, says: "- [ ]", command: block("checkbox") },
  { title: t.table, command: insertBlock("| \0 |  |\n| --- | --- |\n|  |  |") },
  { title: t.quote, says: ">", command: block("quote") },
  { title: t.code, says: "```", command: insertBlock("```\n\0\n```") },
  {
    title: t.picture,
    says: "![[",
    command: typed(() => "![["),
    asks: "picture",
  },
  { title: t.noteLink, says: "[[", command: typed(() => "[["), asks: "note" },
  {
    title: t.today,
    command: typed(() =>
      new Intl.DateTimeFormat(document.documentElement.lang || undefined, {
        dateStyle: "long",
      }).format(),
    ),
  },
];

/** The commands that `words` may mean, those that begin with it first. `others` are there to link to. */
export function menuFor(
  words: string,
  others: boolean,
  texts: WriteTexts,
): readonly Command[] {
  const wanted = words.toLowerCase();
  const begins = ({ title }: Command): boolean =>
    title.toLowerCase().startsWith(wanted);
  return commands(texts)
    .filter(
      ({ title, asks }) =>
        (others || !asks) && title.toLowerCase().includes(wanted),
    )
    .sort((a, b) => Number(begins(b)) - Number(begins(a)));
}
