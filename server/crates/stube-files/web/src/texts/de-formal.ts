import type { WindowTexts } from "./context.ts";
import { dialogs } from "./dialogs-de-formal.ts";
import { editor } from "./editor-de-formal.ts";
import { files } from "./files-de-formal.ts";
import { frame } from "./frame-de-formal.ts";
import { handed } from "./handed-de-formal.ts";
import { letters } from "./letters-de-formal.ts";
import { note } from "./note-de-formal.ts";
import { window } from "./notes-de-formal.ts";
import { paper } from "./paper-de-formal.ts";
import { paperwork } from "./paperwork-de-formal.ts";
import { trash } from "./trash-de-formal.ts";
import { versions } from "./versions-de-formal.ts";
import { viewer } from "./viewer-de-formal.ts";

export const texts: WindowTexts = {
  dialogs,
  editor,
  files,
  frame,
  handed,
  letters,
  note,
  notes: window,
  paper,
  paperwork,
  trash,
  versions,
  viewer,
};
