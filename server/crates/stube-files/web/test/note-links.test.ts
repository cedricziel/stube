import { describe, expect, it } from "vitest";
import type { NoteLink } from "../src/note-marks.ts";
import { type NotePart, parseNote } from "../src/note-tree.ts";
import marks from "./note-marks.json";

/** Every link of a note, in order. */
function linksOf(parts: readonly NotePart[]): NoteLink[] {
  return parts.flatMap((part) => {
    if (part.is === "note") return [part.link];
    if (part.is === "table") return part.rows.flat().flatMap((cell) => linksOf(cell.parts));
    return "parts" in part ? linksOf(part.parts) : [];
  });
}

describe("Links in a note", () => {
  it.each(marks)("note_marks: $about", ({ source, links }) => {
    expect(linksOf(parseNote(source) ?? [])).toEqual(links);
  });

  it("a_link_in_code_stays_text", () => {
    expect(parseNote("`[[A]]`")).toEqual([{ is: "p", parts: [{ is: "code", text: "[[A]]" }] }]);
  });
});
