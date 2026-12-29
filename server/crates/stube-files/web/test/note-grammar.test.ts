import { describe, expect, it } from "vitest";
import { type NoteLink, tagOf } from "../src/note-marks.ts";
import { inLink, markdown, noteLinkOf, propertiesOf } from "../src/write/grammar.ts";
import { posesAs } from "../src/write/live.ts";
import cases from "./note-marks.json";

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

  it("a_hostile_paragraph_does_not_hold_the_page_up", () => {
    const many = 1 << 18;
    for (const piece of ["*_", "a**b ", "[", "[a](", "![[", "<", "`a ", "~~a ", "| ", "> ", "[a]: b\n", "a@"]) {
      const parse = markdown.parser.startParse(piece.repeat(many / piece.length));
      let longest = 0;
      for (let done = null; !done;) {
        const from = performance.now();
        done = parse.advance();
        longest = Math.max(longest, performance.now() - from);
      }
      expect(longest, piece).toBeLessThan(1000);
    }
  });

  it("a_link_poses_when_its_words_are_another_address", () => {
    const same = ["our house", "example.org", "https://www.example.org/way?x=1", "EXAMPLE.org:443", "at 10.30"];
    for (const words of same) expect(posesAs(words, "example.org"), words).toBe(false);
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
    for (const words of other) expect(posesAs(words, "example.org"), words).toBe(true);
    expect(posesAs("kim@example.org", "kim@example.org")).toBe(false);
  });
});
