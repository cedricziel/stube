/** Shows the pictures on their way into a note where they will stand. The text knows nothing of them. */
import {
  type EditorState,
  type Extension,
  StateEffect,
} from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  ViewPlugin,
  type ViewUpdate,
  WidgetType,
} from "@codemirror/view";
import { mount, unmount } from "svelte";
import type { Adding, Coming } from "../notes/adding.svelte.ts";
import { placeOf } from "./bytes.ts";
import ComingLine from "./ComingLine.svelte";

/** Another picture is on its way, or one less. */
export const other = StateEffect.define<readonly Coming[]>();

/** Where the character `at` of the note's file stands in the editor. */
export function seatOf(state: EditorState, at: number): number {
  let [low, high] = [0, state.doc.length];
  while (low < high) {
    const middle = (low + high) >> 1;
    if (placeOf(state, middle) < at) low = middle + 1;
    else high = middle;
  }
  return low;
}

const lines = new WeakMap<HTMLElement, Record<string, unknown>>();

class Line extends WidgetType {
  readonly #coming: Coming;
  readonly #adding: Adding;
  constructor(coming: Coming, adding: Adding) {
    super();
    this.#coming = coming;
    this.#adding = adding;
  }
  override eq(next: Line): boolean {
    return next.#coming === this.#coming;
  }
  override toDOM(view: EditorView): HTMLElement {
    const el = document.createElement("span");
    el.className = "coming";
    const [coming, adding] = [this.#coming, this.#adding];
    lines.set(
      el,
      mount(ComingLine, {
        target: el,
        props: {
          coming,
          texts: adding.texts.write.coming,
          onretry: () => {
            adding.retry(coming);
            view.focus();
          },
          onremove: () => {
            adding.remove(coming);
            view.focus();
          },
        },
      }),
    );
    return el;
  }
  override destroy(el: HTMLElement): void {
    const line = lines.get(el);
    if (line) void unmount(line);
  }
  override ignoreEvent(): boolean {
    return true;
  }
}

export const comingTo = (adding: Adding): Extension =>
  ViewPlugin.fromClass(
    class {
      drawn: DecorationSet;
      constructor({ state }: EditorView) {
        this.drawn = draw(state, adding);
      }
      update({
        docChanged,
        changes,
        startState,
        state,
        transactions,
      }: ViewUpdate): void {
        if (docChanged)
          for (const one of adding.items)
            one.at = placeOf(
              state,
              changes.mapPos(seatOf(startState, one.at), -1),
            );
        if (
          docChanged ||
          transactions.some(({ effects }) =>
            effects.some((effect) => effect.is(other)),
          )
        )
          this.drawn = draw(state, adding);
      }
    },
    { decorations: ({ drawn }) => drawn },
  );

const draw = (state: EditorState, adding: Adding): DecorationSet =>
  Decoration.set(
    adding.items.map((one) =>
      Decoration.widget({ widget: new Line(one, adding), side: -1 }).range(
        seatOf(state, one.at),
      ),
    ),
    true,
  );

/** The files of a paste or drop. Words win: a table or a page brings a picture of itself along. */
export function filesOf(data: DataTransfer | null): readonly File[] {
  const files = [...(data?.files ?? [])];
  const words = data?.getData("text/plain").trim() ?? "";
  // A file manager puts the names there.
  return words && !files.some(({ name }) => words.includes(name)) ? [] : files;
}
