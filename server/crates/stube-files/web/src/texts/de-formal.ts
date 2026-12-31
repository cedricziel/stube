import type { WindowTexts } from "./context.ts";
import { dialogs } from "./dialogs-de-formal.ts";
import { files } from "./files-de-formal.ts";
import { note } from "./note-de-formal.ts";
import { window } from "./notes-de-formal.ts";
import { versions } from "./versions-de-formal.ts";

export const texts: WindowTexts = { dialogs, files, note, notes: window, versions };
