/** Writes in a note as a person does, where jsdom has no layout to press on. */
import { EditorView } from "@codemirror/view";
import { fireEvent } from "@testing-library/dom";
import { flushSync } from "svelte";

function viewOf(note: HTMLElement): EditorView {
  const view = EditorView.findFromDOM(note);
  if (!view) throw new Error("not a note to write in");
  return view;
}

/** What the note says, with one kind of line end. */
export const textOf = (note: HTMLElement): string =>
  viewOf(note).state.doc.toString();

/** Replaces the text, with the cursor at its end. */
export function write(note: HTMLElement, text: string): void {
  const view = viewOf(note);
  view.focus();
  view.dispatch({
    changes: { from: 0, to: view.state.doc.length, insert: text },
    selection: { anchor: text.length },
    userEvent: "input.type",
  });
  // A person's next act is an event of its own, and the page has caught up by then.
  flushSync();
}

/** Puts the cursor into `words`. */
export function enter(note: HTMLElement, words: string): void {
  const view = viewOf(note);
  const at = view.state.doc.toString().indexOf(words);
  if (at < 0) throw new Error(`"${words}" is not in the note`);
  view.focus();
  view.dispatch({ selection: { anchor: at + Math.floor(words.length / 2) } });
}

/** The line the cursor is in, and its place in it. */
export function cursorOf(note: HTMLElement): { line: string; at: number } {
  const { doc, selection } = viewOf(note).state;
  const { text, from } = doc.lineAt(selection.main.head);
  return { line: text, at: selection.main.head - from };
}

export const saveNow = (note: HTMLElement): boolean =>
  fireEvent.keyDown(note, { key: "s", ctrlKey: true });
