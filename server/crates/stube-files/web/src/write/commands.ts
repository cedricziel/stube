/** What the menu and the bar of a note do. Each changes only the lines it is asked for. */
import { syntaxTree } from "@codemirror/language";
import {
  type ChangeSpec,
  EditorSelection,
  type EditorState,
  type StateCommand,
} from "@codemirror/state";
import { rowAt } from "./table.ts";

type Style = "StrongEmphasis" | "Emphasis";
const SIGN: Record<Style, string> = { StrongEmphasis: "**", Emphasis: "*" };

/** What stands in front of the words of a line. */
const FRONT =
  /^(\s*)(#{1,6}\s+|>\s?|[-*+]\s+\[[ xX]\]\s+|[-*+]\s+|\d+[.)]\s+)?/;
const BLOCK = {
  heading: { sign: "## ", is: /^#{1,6}\s/ },
  list: { sign: "- ", is: /^[-*+]\s+(?!\[[ xX]\]\s)/ },
  checkbox: { sign: "- [ ] ", is: /^[-*+]\s+\[[ xX]\]\s/ },
  quote: { sign: "> ", is: /^>/ },
} as const;
export type Block = keyof typeof BLOCK;

/** The signs around the selection when all of it has the style. */
function around(state: EditorState, from: number, to: number, style: Style) {
  for (let node = syntaxTree(state).resolveInner(from, 1); ;) {
    if (node.name === style && node.to >= to)
      return node.getChildren("EmphasisMark");
    if (!node.parent) return undefined;
    node = node.parent;
  }
}

/** Makes the selection bold or italic, or plain again. Without one, the word at the cursor. */
export const toggle =
  (style: Style): StateCommand =>
  ({ state, dispatch }) => {
    const sign = SIGN[style];
    const next = state.changeByRange((range) => {
      const { from, to } = range.empty
        ? (state.wordAt(range.head) ?? range)
        : range;
      const signs = around(state, from, to, style);
      if (signs) {
        const changes = state.changes(signs);
        return { changes, range: range.map(changes) };
      }
      if (from === to)
        return {
          changes: { from, insert: sign + sign },
          range: EditorSelection.cursor(from + sign.length),
        };
      const changes: ChangeSpec[] = [];
      // A style ends with its paragraph, so each line gets its own signs, inside of its words.
      for (
        let line = state.doc.lineAt(from);
        ;
        line = state.doc.line(line.number + 1)
      ) {
        const start = Math.max(
          from,
          line.from + (FRONT.exec(line.text)?.[0].length ?? 0),
        );
        const words = state.sliceDoc(start, Math.min(to, line.to));
        const first = start + (words.length - words.trimStart().length);
        const last = start + words.trimEnd().length;
        if (last > first)
          changes.push(
            { from: first, insert: sign },
            { from: last, insert: sign },
          );
        if (line.to >= to) break;
      }
      const set = state.changes(changes);
      return {
        changes: set,
        range: range.empty
          ? EditorSelection.cursor(set.mapPos(range.head, 1))
          : EditorSelection.range(set.mapPos(from, 1), set.mapPos(to, -1)),
      };
    });
    dispatch(
      state.update(next, { userEvent: "input.style", scrollIntoView: true }),
    );
    return true;
  };

/** Makes a link of the selection and asks for its address, or an empty link. */
export const link: StateCommand = ({ state, dispatch }) => {
  const { from, to } = state.selection.main;
  const words = state.sliceDoc(from, to);
  if (words.includes("\n")) return false;
  dispatch(
    state.update({
      changes: { from, to, insert: `[${words}]()` },
      selection: { anchor: words ? from + words.length + 3 : from + 1 },
      userEvent: "input.style",
      scrollIntoView: true,
    }),
  );
  return true;
};

/** Makes each selected line a heading, an item or a quote, or a plain line again. */
export const block =
  (kind: Block): StateCommand =>
  ({ state, dispatch }) => {
    const { sign, is } = BLOCK[kind];
    const lines = [];
    const { from, to } = state.selection.main;
    for (
      let line = state.doc.lineAt(from);
      ;
      line = state.doc.line(line.number + 1)
    ) {
      if (line.text.trim() || line.to >= to) lines.push(line);
      if (line.to >= to) break;
    }
    const off = lines.every(({ text }) => is.test(text.trimStart()));
    const changes = lines.map(({ from, text }) => {
      const [, blanks = "", front = ""] = FRONT.exec(text) ?? [];
      const at = from + blanks.length;
      return { from: at, to: at + front.length, insert: off ? "" : sign };
    });
    const set = state.changes(changes);
    dispatch(
      state.update({
        changes: set,
        selection: state.selection.map(set, 1),
        userEvent: "input.block",
        scrollIntoView: true,
      }),
    );
    return true;
  };

/** Puts `text` on lines of its own after the cursor's, with the cursor at the NUL in it. */
export const insertBlock =
  (text: string): StateCommand =>
  ({ state, dispatch }) => {
    const line = state.doc.lineAt(state.selection.main.head);
    const empty = !line.text.trim();
    const above =
      line.number > 1 && empty
        ? state.doc.line(line.number - 1).text.trim()
        : "";
    const below =
      line.number < state.doc.lines
        ? state.doc.line(line.number + 1).text.trim()
        : "";
    const before = empty ? (above ? "\n" : "") : "\n\n";
    const insert = before + text + (below ? "\n" : "");
    const caret = insert.indexOf("\0");
    const from = empty ? line.from : line.to;
    dispatch(
      state.update({
        changes: { from, to: line.to, insert: insert.replace("\0", "") },
        selection: { anchor: from + (caret < 0 ? insert.length : caret) },
        userEvent: "input.block",
        scrollIntoView: true,
      }),
    );
    return true;
  };

/** Goes to another cell of a table: the next one, the one before, or the one below. */
export const cell =
  (to: "next" | "before" | "below"): StateCommand =>
  ({ state, dispatch }) => {
    const { main } = state.selection;
    const here = rowAt(state, main.head);
    if (!here || (to === "below" && !main.empty)) return false;
    // Before a sign one is still in the cell that ends there.
    const column = Math.max(
      0,
      here.cells.filter(({ start }) => start < main.head).length - 1,
    );
    const row = (way: 1 | -1) => {
      for (
        let number = here.line.number + way;
        number >= 1 && number <= state.doc.lines;
        number += way
      ) {
        const other = rowAt(state, state.doc.line(number).from);
        if (!other) return undefined;
        if (!other.rule) return other;
      }
      return undefined;
    };
    const go = (found: { from: number; to: number } | undefined): boolean => {
      if (found)
        dispatch(
          state.update({
            selection: {
              anchor: to === "below" ? found.to : found.from,
              head: found.to,
            },
            scrollIntoView: true,
          }),
        );
      return found !== undefined;
    };
    if (to === "before")
      return go(here.cells[column - 1] ?? row(-1)?.cells.at(-1));
    if (to === "next" && go(here.cells[column + 1] ?? row(1)?.cells[0]))
      return true;
    if (to === "below" && go(row(1)?.cells[column])) return true;
    // The table goes on where it ended.
    const at = here.line.to;
    const wanted = to === "below" ? column : 0;
    dispatch(
      state.update({
        changes: { from: at, insert: `\n|${"  |".repeat(here.cells.length)}` },
        selection: { anchor: at + 3 + wanted * 3 },
        userEvent: "input.row",
        scrollIntoView: true,
      }),
    );
    return true;
  };

/** At the edge of a cell there is nothing to delete: the sign beside it holds the table together. */
export const edge =
  (way: "before" | "after"): StateCommand =>
  ({ state }) => {
    const { main } = state.selection;
    if (!main.empty) return false;
    const row = rowAt(state, main.head);
    return (
      row?.cells.some(
        ({ from, to }) => (way === "before" ? from : to) === main.head,
      ) ?? false
    );
  };

const ITEM = /^(\s*)([-*+]|\d+[.)])\s+/;
/** Puts the selected items of a list one step deeper or back. */
export const indent =
  (way: "in" | "out"): StateCommand =>
  ({ state, dispatch }) => {
    const { from, to } = state.selection.main;
    const first = state.doc.lineAt(from);
    if (!ITEM.test(first.text)) return false;
    // An item goes under the one above it. Without one it would be code.
    if (
      way === "in" &&
      (first.number === 1 || !ITEM.test(state.doc.line(first.number - 1).text))
    )
      return true;
    const changes: ChangeSpec[] = [];
    const step =
      way === "in"
        ? (ITEM.exec(state.doc.line(first.number - 1).text)?.[2]?.length ?? 1) +
          1
        : 0;
    for (let line = first; ; line = state.doc.line(line.number + 1)) {
      if (way === "in")
        changes.push({ from: line.from, insert: " ".repeat(step) });
      else
        changes.push({
          from: line.from,
          to: line.from + (/^(?:\t| {1,3})/.exec(line.text)?.[0].length ?? 0),
        });
      if (line.to >= to) break;
    }
    dispatch(
      state.update({
        changes,
        userEvent: "input.indent",
        scrollIntoView: true,
      }),
    );
    return true;
  };
