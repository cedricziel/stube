import { describe, expect, it } from "vitest";
import { joined } from "../src/notes/join.ts";

const BASE = "# Trip\n\nTent\nStove\n\nLeave on Friday\n\nBack on Sunday\n";

describe("Joining two texts", () => {
  it("changes_in_different_lines_are_both_there", () => {
    expect(
      joined(
        BASE,
        BASE.replace("Tent", "Big tent"),
        BASE.replace("Sunday", "Monday"),
      ),
    ).toBe(BASE.replace("Tent", "Big tent").replace("Sunday", "Monday"));
    expect(joined(BASE, `Mine\n${BASE}`, `${BASE}Theirs\n`)).toBe(
      `Mine\n${BASE}Theirs\n`,
    );
  });

  it("the_same_or_a_neighbouring_line_is_not_joined", () => {
    expect(
      joined(BASE, BASE.replace("Tent", "A"), BASE.replace("Tent", "B")),
    ).toBeUndefined();
    expect(
      joined(BASE, BASE.replace("Tent", "A"), BASE.replace("Stove", "B")),
    ).toBeUndefined();
    expect(joined(BASE, `${BASE}Mine\n`, `${BASE}Theirs\n`)).toBeUndefined();
    expect(
      joined(BASE, BASE.replace("Tent\n", ""), BASE.replace("Tent", "Tents")),
    ).toBeUndefined();
  });

  it("one_line_between_them_is_enough", () => {
    const base = "a\nb\nc\n";
    expect(joined(base, "A\nb\nc\n", "a\nb\nC\n")).toBe("A\nb\nC\n");
  });

  it("the_same_change_of_both_is_there_once", () => {
    const both = BASE.replace("Tent", "Big tent");
    expect(joined(BASE, both, both)).toBe(both);
    expect(joined(BASE, both, both.replace("Sunday", "Monday"))).toBe(
      both.replace("Sunday", "Monday"),
    );
  });

  const table =
    "Before\n\n| A | B |\n| - | - |\n| 1 | 2 |\n| 3 | 4 |\n| 5 | 6 |\n\nAfter\n";
  const code = "Before\n\n```\none\ntwo\nthree\nfour\n```\n\nAfter\n";
  const top =
    "---\ntitle: Trip\nday: 1\nplace: Lake\ntags: a\n---\n\nText\n\nEnd\n";
  for (const [name, base, one, other] of [
    ["table", table, ["| 1 |", "| 7 |"], ["| 5 |", "| 8 |"]],
    ["code", code, ["one", "1"], ["four", "4"]],
    ["properties", top, ["Trip", "Tour"], ["tags: a", "tags: b"]],
  ] as const) {
    it(`a_block_is_one_piece: ${name}`, () => {
      expect(
        joined(
          base,
          base.replace(one[0], one[1]),
          base.replace(other[0], other[1]),
        ),
      ).toBeUndefined();
      const last = base.replace(/(After|End)\n$/, "Changed\n");
      expect(joined(base, base.replace(one[0], one[1]), last)).toBe(
        last.replace(one[0], one[1]),
      );
    });
  }

  it("a_new_block_does_not_swallow_the_other_change", () => {
    // A fence opened by one person makes the rest of the note code.
    expect(
      joined(
        BASE,
        BASE.replace("Tent", "```\nTent"),
        BASE.replace("Sunday", "Monday"),
      ),
    ).toBeUndefined();
  });

  it("line_ends_and_a_missing_last_one_stay", () => {
    const base = "\uFEFFa\r\nb\r\nc\nd\ne";
    expect(joined(base, base.replace("a", "A"), base.replace("e", "E"))).toBe(
      "\uFEFFA\r\nb\r\nc\nd\nE",
    );
  });

  it("every_line_typed_by_either_is_in_the_result", () => {
    let seed = 11;
    const next = (below: number): number => {
      seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
      return Math.floor((seed / 2 ** 32) * below);
    };
    let done = 0;
    for (let round = 0; round < 400; round++) {
      const base = Array.from({ length: 30 }, (_, n) =>
        n % 7 === 3 ? "" : `line ${String(next(9))}`,
      );
      const change = (who: string) => {
        const lines = [...base];
        const typed: string[] = [];
        for (let n = 0; n < 2; n++) {
          const line = `${who} ${String(round)} ${String(n)}`;
          typed.push(line);
          lines.splice(next(lines.length), next(2), line);
        }
        return { lines, typed: typed.filter((line) => lines.includes(line)) };
      };
      const a = change("mine");
      const b = change("theirs");
      const result = joined(
        base.join("\n"),
        a.lines.join("\n"),
        b.lines.join("\n"),
      );
      if (result === undefined) continue;
      done += 1;
      const lines = result.split("\n");
      for (const line of [...a.typed, ...b.typed])
        expect(lines.filter((one) => one === line)).toHaveLength(1);
      expect(
        joined(base.join("\n"), b.lines.join("\n"), a.lines.join("\n")),
      ).toBe(result);
    }
    expect(done).toBeGreaterThan(200);
  });

  it("a_long_note_takes_no_noticeable_time", () => {
    const base = Array.from(
      { length: 4000 },
      (_, n) => `Line ${String(n)} with some words in it, about 50 long`,
    ).join("\n");
    const from = performance.now();
    expect(
      joined(
        base,
        base.replace("Line 10 ", "Mine "),
        base.replace("Line 3900 ", "Theirs "),
      ),
    ).toContain("Theirs");
    expect(performance.now() - from).toBeLessThan(1000);
  });
});
