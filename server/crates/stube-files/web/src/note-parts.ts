/** Looks into a parsed note without loading the parser, which belongs in the worker. */
import type { NotePart } from "./note-tree.ts";

export type { NotePart };

/** Whether the note shows a picture of the notebook. */
export function holdsPicture(parts: readonly NotePart[]): boolean {
  return parts.some((part) => {
    if (part.is === "picture") return true;
    if (part.is === "note") return part.link.embed === true;
    if (part.is === "table")
      return part.rows.flat().some((cell) => holdsPicture(cell.parts));
    return "parts" in part && holdsPicture(part.parts);
  });
}

/** What a list item says, without the lists in it: the name of its checkbox. */
export function itemWords(parts: readonly NotePart[]): string {
  const words = (part: NotePart): string => {
    if (part.is === "text" || part.is === "code") return part.text;
    if (part.is === "tag") return `#${part.tag}`;
    if (part.is === "note") return part.link.text ?? part.link.name;
    if (part.is === "picture") return part.words;
    if (part.is === "br") return " ";
    return "parts" in part && !/^[ou]l$/.test(part.is)
      ? part.parts.map(words).join("")
      : "";
  };
  return parts.map(words).join(" ").replace(/\s+/g, " ").trim() || "Checkbox";
}
