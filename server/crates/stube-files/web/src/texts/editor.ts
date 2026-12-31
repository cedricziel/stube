import { windowTexts } from "./context.ts";
import { editor, type EditorTexts } from "./editor-en.ts";

/** What the dialog says that edits a note in Files. Call it while a component starts. */
export const editorTexts = (): EditorTexts => windowTexts()?.editor ?? editor;
