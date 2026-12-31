import { windowTexts } from "./context.ts";
import { type NoteTexts, note } from "./note-en.ts";

export type { NoteTexts } from "./note-en.ts";

/** What the page of a note says. Call it while a component starts. */
export const noteTexts = (): NoteTexts => windowTexts()?.note ?? note;
