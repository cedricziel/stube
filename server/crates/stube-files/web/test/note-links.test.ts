import { render } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import NoteView from "../src/NoteView.svelte";
import type { NoteLink } from "../src/note-marks.ts";
import { type NotePart, parseNote } from "../src/note-tree.ts";
import marks from "./note-marks.json";

/** Every link and tag of a note, in order. */
function marksOf(parts: readonly NotePart[]): (NoteLink | string)[] {
  return parts.flatMap((part) => {
    if (part.is === "note") return [part.link];
    if (part.is === "tag") return [part.tag];
    if (part.is === "table")
      return part.rows.flat().flatMap((cell) => marksOf(cell.parts));
    return "parts" in part ? marksOf(part.parts) : [];
  });
}

describe("Links in a note", () => {
  it.each(marks)("note_marks: $about", ({ source, links, tags }) => {
    const found = marksOf(parseNote(source) ?? []);
    expect(found.filter((mark) => typeof mark !== "string")).toEqual(links);
    expect(found.filter((mark) => typeof mark === "string")).toEqual(tags);
  });

  it("the_words_around_a_tag_stay", () => {
    expect(parseNote("In (#a) #house/roof/, #b.")).toEqual([
      {
        is: "p",
        parts: [
          { is: "text", text: "In (#a) " },
          { is: "tag", tag: "house/roof" },
          { is: "text", text: "/, " },
          { is: "tag", tag: "b" },
          { is: "text", text: "." },
        ],
      },
    ]);
  });

  it("a_link_in_code_stays_text", () => {
    expect(parseNote("`[[A]]`")).toEqual([
      { is: "p", parts: [{ is: "code", text: "[[A]]" }] },
    ]);
  });

  it("a_note_of_very_many_links_falls_back_to_the_source", () => {
    // In paragraphs: thousands of brackets in one line alone keep the parser busy for seconds.
    const note = (link: string, times: number) =>
      `${link.repeat(100)}\n\n`.repeat(times / 100);
    expect(marksOf(parseNote(note("[[a]]", 10_000)) ?? [])).toHaveLength(
      10_000,
    );
    // A note of 1 MB, the most that is read.
    expect(parseNote("[[a]]".repeat(209_000))).toBeNull();
    expect(parseNote(note("a[[b]]", 11_000))).toBeNull();
  });

  it("each_link_is_looked_up_once", () => {
    const known = vi.fn(({ name }: NoteLink) => name === "A");
    const tree = parseNote("[[A]] and [[B]]") ?? [];
    const { container } = render(NoteView, { tree, known, onfollow: vi.fn() });
    expect(
      [...container.querySelectorAll(".missing")].map(
        (link) => link.textContent,
      ),
    ).toEqual(["B"]);
    expect(known).toHaveBeenCalledTimes(2);
  });
});
