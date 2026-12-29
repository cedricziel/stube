import { describe, expect, it } from "vitest";
import { nameOf } from "../src/notes/names.ts";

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
