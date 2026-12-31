import { windowTexts } from "./context.ts";
import { type NotesTexts, window } from "./notes-en.ts";

/** What the window of Notes says. Call it while a component starts. */
export const notesTexts = (): NotesTexts => windowTexts()?.notes ?? window;
