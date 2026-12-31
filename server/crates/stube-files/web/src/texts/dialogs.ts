import { windowTexts } from "./context.ts";
import { type DialogTexts, dialogs } from "./dialogs-en.ts";

/** What the dialogs for a name and for a folder say. Call it while a component starts. */
export const dialogTexts = (): DialogTexts => windowTexts()?.dialogs ?? dialogs;
