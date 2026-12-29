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
