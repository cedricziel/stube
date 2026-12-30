/** What a move of a note says, and what its Undo needs. */
import type { Entry, Moved } from "./api.ts";

export interface MovedNote {
  /** The note as it was before. */
  readonly note: Entry;
  readonly book: string;
  /** The folder it is in now, as a person says it. */
  readonly folder: string;
  readonly done: Moved;
  /** Only the file was moved, so only the file goes back. */
  readonly alone: boolean;
}

export const inNotes = (count: number): string =>
  `Links in ${count === 1 ? "1 note" : `${String(count)} notes`}`;
