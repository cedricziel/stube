/** The rows and cells of a table in the text of a note. */
import { syntaxTree } from "@codemirror/language";
import type { EditorState, Line } from "@codemirror/state";
import type { SyntaxNode } from "@lezer/common";

export interface Cell {
  /** Where its sign stands, which belongs to the cell. */
  readonly start: number;
  readonly end: number;
  /** Its words. An empty cell has a place to write in. */
  readonly from: number;
  readonly to: number;
}
export interface Row {
  readonly line: Line;
  /** The row that parts the head from the rest. */
  readonly rule: boolean;
  readonly cells: readonly Cell[];
}

/** The cells of the row `node`, a head, a row or the rule between them. */
export function rowOf(state: EditorState, node: SyntaxNode): Row {
  const line = state.doc.lineAt(node.from);
  const signs = node.getChildren("TableDelimiter").map(({ from }) => from);
  const first = line.from + line.text.length - line.text.trimStart().length;
  const starts = signs[0] === first ? [...signs] : [line.from, ...signs];
  // What follows the last sign is a cell only when something is in it.
  if (
    starts.length > 1 &&
    !state.sliceDoc((starts.at(-1) ?? 0) + 1, line.to).trim()
  )
    starts.pop();
  const cells = starts.map((start, at) => {
    const next = starts[at + 1] ?? line.to;
    const last = signs.find((sign) => sign > start) ?? next;
    const inside = state.sliceDoc(start, last).startsWith("|")
      ? start + 1
      : start;
    const text = state.sliceDoc(inside, last);
    const blank = !text.trim();
    const from = blank
      ? inside + (text.length > 1 ? 1 : 0)
      : inside + text.length - text.trimStart().length;
    return {
      start,
      end: next,
      from,
      to: blank ? from : inside + text.trimEnd().length,
    };
  });
  return { line, rule: node.name === "TableDelimiter", cells };
}

/** The row of a table at `at`. */
export function rowAt(state: EditorState, at: number): Row | undefined {
  const line = state.doc.lineAt(at);
  const middle = line.from + line.text.length - line.text.trimStart().length;
  for (
    let node: SyntaxNode | null = syntaxTree(state).resolveInner(middle, 1);
    node;
    node = node.parent
  )
    if (
      node.name === "TableHeader" ||
      node.name === "TableRow" ||
      (node.name === "TableDelimiter" && node.parent?.name === "Table")
    )
      return rowOf(state, node);
  return undefined;
}
