import { windowTexts } from "./context.ts";
import { trash, type TrashTexts } from "./trash-en.ts";

/** What restoring from the trash says. Call it while a component starts. */
export const trashTexts = (): TrashTexts => windowTexts()?.trash ?? trash;
