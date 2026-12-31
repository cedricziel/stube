import { windowTexts } from "./context.ts";
import { files, type FilesTexts } from "./files-en.ts";

export type { FilesTexts } from "./files-en.ts";

/** What lists, places and the search of files say. Call it while a component starts. */
export const filesTexts = (): FilesTexts => windowTexts()?.files ?? files;
