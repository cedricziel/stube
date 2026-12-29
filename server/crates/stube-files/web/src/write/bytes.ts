/**
 * A note in the editor, byte for byte (notes-daily-use design D6). The editor knows one kind of
 * line end, so what a note has besides it is kept here and follows every change and undo.
 */
import { invertedEffects } from "@codemirror/commands";
import {
  EditorState,
  type Extension,
  MapMode,
  type Range,
  RangeSet,
  RangeValue,
  StateEffect,
  StateField,
  Text,
} from "@codemirror/state";

const BREAK = /\r\n|\r|\n/g;
const MARK = "\uFEFF";

/** A line end unlike the note's usual one, at the place of the break. */
class Other extends RangeValue {
  readonly ending: string;
  constructor(ending: string) {
    super();
    this.ending = ending;
  }
  override eq(other: RangeValue): boolean {
    return other instanceof Other && other.ending === this.ending;
  }
}
// Text typed at the end of a line stands before its break, and the break goes with its own sign.
Other.prototype.startSide = Other.prototype.endSide = 1;
Other.prototype.mapMode = MapMode.TrackAfter;

interface Endings {
  /** A byte order mark, or nothing. */
  readonly before: string;
  /** What a new line ends with. */
  readonly usual: string;
  readonly others: RangeSet<Other>;
}

interface Place {
  readonly at: number;
  readonly ending: string;
}

/** Puts line ends back that an undone change had removed. */
const back = StateEffect.define<readonly Place[]>({
  map: (places, changes) => places.map(({ at, ending }) => ({ at: changes.mapPos(at, 1), ending })),
});

const field = StateField.define<Endings>({
  create: () => ({ before: "", usual: "\n", others: RangeSet.of<Other>([]) }),
  update(value, { changes, docChanged, effects }) {
    const add = effects.flatMap((effect) =>
      effect.is(back) ? effect.value.map(({ at, ending }) => new Other(ending).range(at)) : [],
    );
    if (!docChanged && !add.length) return value;
    const others = value.others.map(changes);
    return {
      ...value,
      others: add.length ? others.update({ add, sort: true }) : others,
    };
  },
});

const undoable = invertedEffects.of(({ startState, changes }) => {
  const { others } = startState.field(field);
  const gone: Place[] = [];
  changes.iterChangedRanges((from, to) => {
    others.between(from, to, (at, _, { ending }) => {
      if (at < to) gone.push({ at, ending });
    });
  });
  return gone.length ? [back.of(gone)] : [];
});

/** The editor's state for `source`, with the cursor at `cursor`. */
export function stateOf(source: string, extensions: Extension, cursor = 0): EditorState {
  const before = source.startsWith(MARK) ? MARK : "";
  const text = source.slice(before.length);
  const ends = text.match(BREAK) ?? [];
  const count = new Map<string, number>();
  for (const end of ends) count.set(end, (count.get(end) ?? 0) + 1);
  const usual = [...count].sort((a, b) => b[1] - a[1])[0]?.[0] ?? "\n";
  const lines = text.split(BREAK);
  const others: Range<Other>[] = [];
  let at = 0;
  for (const [index, ending] of ends.entries()) {
    at += lines[index]?.length ?? 0;
    if (ending !== usual) others.push(new Other(ending).range(at));
    at += 1;
  }
  const doc = Text.of(lines);
  return EditorState.create({
    doc,
    selection: { anchor: Math.min(cursor, doc.length) },
    extensions: [field.init(() => ({ before, usual, others: RangeSet.of(others) })), undoable, extensions],
  });
}

/** The note as it goes into its file. */
export function sourceOf(state: EditorState): string {
  const { before, usual, others } = state.field(field);
  let source = before;
  let from = 0;
  others.between(0, state.doc.length, (at, _, { ending }) => {
    source += state.doc.sliceString(from, at, usual) + ending;
    from = at + 1;
  });
  return source + state.doc.sliceString(from, undefined, usual);
}

/** Where `at` in the editor stands in the note's file, in characters. */
export function placeOf(state: EditorState, at: number): number {
  const { before, usual, others } = state.field(field);
  let place = before.length + at + (state.doc.lineAt(at).number - 1) * (usual.length - 1);
  others.between(0, at, (from, _, { ending }) => {
    if (from < at) place += ending.length - usual.length;
  });
  return place;
}
