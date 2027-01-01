import { describe, expect, it } from "vitest";
import { firstLine, nameOf } from "../src/notes/names.ts";
import { markdown } from "../src/write/grammar.ts";

describe("The name of a new note", () => {
  it.each([
    ["# Shopping\n\n- Milk", "Shopping.md"],
    ["\n\n  \nPlans for May  \nmore", "Plans for May.md"],
    ["## **Trip** to `the lake` ##", "Trip to the lake.md"],
    ["- [ ] Call Kim", "Call Kim.md"],
    ["> 1. Quoted", "Quoted.md"],
    [
      "See [the map](https://example.org/a) and [[Packing list|the list]]",
      "See the map and the list.md",
    ],
    ["#garden", "garden.md"],
    ["2 * 3 * 4", "2 3 4.md"],
    ["Größe und Maß", "Größe und Maß.md"],
    ["買い物", "買い物.md"],
  ])("the_first_line_names_the_note %j", (text, name) => {
    expect(nameOf(text)).toBe(name);
  });

  it.each([
    ["a/b\\c: d?", "a b c d.md"],
    ["...hidden.", "hidden.md"],
    ["Tab\there\u0007", "Tab here.md"],
    ["---\n# After a line", "After a line.md"],
    ["***", "Note.md"],
    ["", "Note.md"],
  ])("signs_and_forbidden_characters_are_left_out %j", (text, name) => {
    expect(nameOf(text)).toBe(name);
  });

  it("a_long_line_ends_between_words_and_fits_a_file_name", () => {
    const name = nameOf("word ".repeat(40));
    expect(name).toBe(`${"word ".repeat(16).trim()}.md`);
    const wide = nameOf("👩‍👩‍👧‍👦".repeat(60));
    expect(new TextEncoder().encode(wide).length).toBeLessThanOrEqual(255);
    expect(wide).toMatch(/^(?:👩‍👩‍👧‍👦)+\.md$/u);
  });
});

describe("The title of a note", () => {
  it.each([
    ["# Lake\n\nText", "heading"],
    ["\n  ## Lake", "heading"],
    ["Lake\n===\nText", "heading"],
    ["Lake\r\n---\r\n", "heading"],
    ["Lake\nand more", "words"],
    ["#lake", "words"],
    ["**Lake**", "words"],
    ["- Lake\n---\n", undefined],
    ["- [ ] Lake\n---", undefined],
    ["1. Lake\n---", undefined],
    ["> Lake\n---\n", undefined],
    ["| Lake |\n| --- |\n", undefined],
    ["```\nLake\n---\n```", undefined],
    ["    # Lake\n", undefined],
    ["* * *\nLake", undefined],
    ["", undefined],
  ])("the_title_is_what_the_editor_draws_as_one %j", (text, kind) => {
    const found = firstLine(text);
    expect(found && (found.heading ? "heading" : "words")).toBe(kind);
    const first =
      markdown.parser.parse(text.replaceAll("\r", "")).topNode.firstChild
        ?.name ?? "";
    expect(
      first.includes("Heading")
        ? "heading"
        : first === "Paragraph"
          ? "words"
          : undefined,
    ).toBe(kind);
  });
});
