import { type Profiler, Session } from "node:inspector";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { type NoteLink, tagOf } from "../src/note-marks.ts";
import {
  inLink,
  markdown,
  noteLinkOf,
  propertiesOf,
} from "../src/write/grammar.ts";
import { posesAs } from "../src/write/live.ts";
import cases from "./note-marks.json";

const session = new Session();
beforeAll(() => {
  session.connect();
  session.post("Profiler.enable");
  session.post("Profiler.startPreciseCoverage", {
    callCount: true,
    detailed: true,
  });
});
afterAll(() => {
  session.disconnect();
});

/** How often the parts of the parser, down to the body of each loop, ran since the last time. */
function ran(): number {
  let scripts: Profiler.ScriptCoverage[] = [];
  session.post("Profiler.takePreciseCoverage", (error, { result }) => {
    if (error) throw error;
    scripts = result;
  });
  return scripts
    .filter(({ url }) => /@lezer\/markdown|write\/grammar/.test(url))
    .flatMap(({ functions }) => functions.flatMap(({ ranges }) => ranges))
    .reduce((sum, { count }) => sum + count, 0);
}

function steps(text: string): number {
  ran();
  markdown.parser.parse(text);
  return ran();
}

describe("Markdown while writing", () => {
  for (const { about, source, links, tags } of cases)
    it(`links_and_tags_are_those_the_server_reads: ${about}`, () => {
      const found: {
        links: (NoteLink | undefined)[];
        tags: (string | undefined)[];
      } = { links: [], tags: [] };
      const top = propertiesOf(source.split("\n"));
      markdown.parser.parse(source).iterate({
        enter: ({ name, from, to, node }) => {
          if (from < top || inLink(node)) return;
          const typed = source.slice(from, to);
          if (name === "NoteLink") found.links.push(noteLinkOf(typed));
          if (name === "Tag") found.tags.push(tagOf(typed.slice(1)));
        },
      });
      expect(found).toEqual({ links, tags });
    });

  // Counts what the parser does instead of asking for a time, which depends on the computer. For a text
  // 8 times as long it is about 8 times as much, or about 64 times when each sign looks at all others.
  it.each([
    "*_",
    "a**b ",
    "[",
    "[a](",
    "![[",
    "<",
    "`a ",
    "~~a ",
    "| ",
    "> ",
    "[a]: b\n",
    "a@",
  ])("a_hostile_paragraph_does_not_hold_the_page_up: %j", (piece) => {
    const short = steps(piece.repeat((1 << 12) / piece.length));
    const long = steps(piece.repeat((1 << 15) / piece.length));
    expect(long / short).toBeLessThan(12);
  });

  it("a_link_poses_when_its_words_are_another_address", () => {
    const same = [
      "our house",
      "example.org",
      "https://www.example.org/way?x=1",
      "EXAMPLE.org:443",
      "at 10.30",
    ];
    for (const words of same)
      expect(posesAs(words, "example.org"), words).toBe(false);
    const other = [
      "bank.example",
      "https://bank.example/in",
      "example.org.bank.example",
      "ｂａｎｋ.example",
      "bank\u200b.example",
      "bank。example",
      "b\u0430nk.example",
      "192.0.2.1",
      "example.org or bank.example",
      "kim@example.org",
    ];
    for (const words of other)
      expect(posesAs(words, "example.org"), words).toBe(true);
    expect(posesAs("kim@example.org", "kim@example.org")).toBe(false);
  });

  it("every_sign_that_looks_like_a_full_stop_counts_as_one", () => {
    // What confusables.txt of Unicode 18 folds to one full stop, and the ones browsers take for one.
    const dots = [
      0x0660, 0x06f0, 0x0701, 0x0702, 0x2024, 0x3002, 0xa4f8, 0xa60e, 0xabec,
      0xfe52, 0xff0e, 0xff61, 0x10a50, 0x1d16d, 0x1ecae,
    ];
    for (const dot of dots) {
      const sign = String.fromCodePoint(dot);
      expect(
        posesAs(`bank${sign}example`, "example.org"),
        dot.toString(16),
      ).toBe(true);
      expect(
        posesAs(`example${sign}org`, "example.org"),
        dot.toString(16),
      ).toBe(false);
    }
  });
});
