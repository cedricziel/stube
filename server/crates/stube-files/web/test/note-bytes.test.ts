import { history, insertNewline, redo, undo } from "@codemirror/commands";
import type { Transaction } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { placeOf, sourceOf, stateOf, towards } from "../src/write/bytes.ts";

/** Notes that an editor with a format of its own would change. */
const AWKWARD: Record<string, string> = {
  empty: "",
  "one line without an end": "Milk",
  "blank lines at both ends": "\n\n\nMilk\n\n\n",
  "windows endings": "# List\r\n\r\n- Milk\r\n- Bread\r\n",
  "mixed endings": "a\r\nb\nc\r\n\nd\re\n\r\n\r\rf",
  "an old ending only": "a\rb\rc",
  "a byte order mark": "\uFEFF# Title\r\ntext\n",
  "a mark within": "a\uFEFFb\n\uFEFF\n",
  "blanks at the end of lines": "hard break  \nnext \t\n   \n\t\n",
  "properties at the top": "---\r\ntitle:   A  \ntags: [a,b]\r\n---\r\n\nText",
  "signs in every style":
    "* a\n+ b\n- c\n1) d\n  7. e\n__f__ *g* _h_ ***i***\n\nSetext\n===\n\nOther\n-\n",
  "unknown syntax":
    "::: note\n{{thing}} $$x^2$$ <b onclick=1>c</b> &amp; \\* [^1]\n:::\n\n[^1]: End",
  "a table that is not even": "|a|b|\n|-|:-:|\n|1|\n| 2 | 3 | 4 |",
  checkboxes: "- [ ] a\r\n- [X] b\n- [x]   c\r\n* [ ]",
  fences: "````js\r\n```\n````\n~~~\nopen",
  "other line signs": "a\u2028b\u2029c\u0085d\vf\fg\0h",
  "signs of two halves": "👩‍👩‍👧 e\u0301 \uD83D\r\n",
};

/** The same numbers on every run. */
function numbers(seed: number): (below: number) => number {
  let state = seed;
  return (below) => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return Math.floor((state / 2 ** 32) * below);
  };
}

const PIECES = [
  "x",
  " ",
  "\n",
  "**",
  "- [ ] ",
  "`",
  "\n\n# ",
  "ü",
  "](",
  "\r\n",
  "👧",
];

describe("The bytes of a note", () => {
  for (const [name, source] of Object.entries(AWKWARD)) {
    it(`opening_and_moving_changes_nothing: ${name}`, () => {
      let state = stateOf(source, [history()]);
      expect(sourceOf(state)).toBe(source);
      const next = numbers(7);
      for (let step = 0; step < 50; step++) {
        state = state.update({
          selection: {
            anchor: next(state.doc.length + 1),
            head: next(state.doc.length + 1),
          },
        }).state;
      }
      expect(sourceOf(state)).toBe(source);
    });

    it(`typing_and_undoing_gives_the_same_bytes: ${name}`, () => {
      for (let seed = 1; seed <= 60; seed++) {
        const next = numbers(seed);
        let state = stateOf(source, [
          history({ newGroupDelay: seed % 2 ? 0 : 500 }),
        ]);
        const dispatch = (one: Transaction): void => {
          state = one.state;
        };
        for (let step = 0; step < 12; step++) {
          const ends = [
            next(state.doc.length + 1),
            next(state.doc.length + 1),
          ].sort((a, b) => a - b);
          const [from = 0, far = 0] = ends;
          const what = next(4);
          const to = what === 0 ? from : Math.min(far, from + next(6));
          const insert = what === 1 ? "" : (PIECES[next(PIECES.length)] ?? "");
          if (what === 3) {
            state = state.update({ selection: { anchor: from } }).state;
            insertNewline({ state, dispatch });
          } else {
            state = state.update({
              changes: { from, to, insert },
              selection: { anchor: from },
            }).state;
          }
        }
        const end = sourceOf(state);
        while (undo({ state, dispatch }));
        expect(sourceOf(state), `seed ${String(seed)}`).toBe(source);
        while (redo({ state, dispatch }));
        expect(sourceOf(state), `seed ${String(seed)} again`).toBe(end);
        while (undo({ state, dispatch }));
        expect(sourceOf(state)).toBe(source);
      }
    });
  }

  it("a_change_leaves_every_other_byte", () => {
    for (const source of Object.values(AWKWARD)) {
      const state = stateOf(source, []);
      for (let line = 1; line <= state.doc.lines; line++) {
        const { to } = state.doc.line(line);
        const at = placeOf(state, to);
        const typed = state.update({
          changes: { from: to, insert: "x" },
        }).state;
        expect(sourceOf(typed)).toBe(
          `${source.slice(0, at)}x${source.slice(at)}`,
        );
      }
    }
  });

  it("a_new_line_ends_like_the_others", () => {
    const state = stateOf("a\r\nb\r\nc\nd", []);
    expect(
      sourceOf(state.update({ changes: { from: 1, insert: "\n" } }).state),
    ).toBe("a\r\n\r\nb\r\nc\nd");
  });
});

describe("Text from elsewhere", () => {
  it("leaves_the_cursor_in_its_words_and_undo_to_the_person", () => {
    let state = stateOf("# List\r\n\r\nMilk\r\nBread\r\n", [history()]);
    const dispatch = (one: Transaction): void => {
      state = one.state;
    };
    const at = state.doc.toString().indexOf("Bread") + 5;
    dispatch(
      state.update({
        changes: { from: at, insert: "s" },
        selection: { anchor: at + 1 },
        userEvent: "input.type",
      }),
    );
    const change = towards(
      state,
      "# List for Friday\r\n\r\nMilk\r\nBreads\r\n",
    );
    expect(change).toBeDefined();
    dispatch(state.update(change ?? {}));
    expect(sourceOf(state)).toBe("# List for Friday\r\n\r\nMilk\r\nBreads\r\n");
    expect(
      state.doc.sliceString(0, state.selection.main.head).endsWith("Breads"),
    ).toBe(true);
    undo({ state, dispatch });
    expect(sourceOf(state)).toBe("# List for Friday\r\n\r\nMilk\r\nBread\r\n");
  });

  it("is_exact_or_refused", () => {
    const all = Object.values(AWKWARD);
    for (const from of all)
      for (const to of all) {
        const state = stateOf(from, [history()]);
        const change = towards(state, to);
        if (change) expect(sourceOf(state.update(change).state)).toBe(to);
      }
  });
});
