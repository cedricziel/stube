import type { WindowTexts } from "./context.ts";
import { bills } from "./bills-de-formal.ts";
import { dialogs } from "./dialogs-de-formal.ts";
import { editor } from "./editor-de-formal.ts";
import { exporting } from "./export-de-formal.ts";
import { files } from "./files-de-formal.ts";
import { frame } from "./frame-de-formal.ts";
import { handed } from "./handed-de-formal.ts";
import { importing } from "./import-de-formal.ts";
import { letters } from "./letters-de-formal.ts";
import { mounts } from "./mounts-de-formal.ts";
import { note } from "./note-de-formal.ts";
import { window } from "./notes-de-formal.ts";
import { paper } from "./paper-de-formal.ts";
import { paperwork } from "./paperwork-de-formal.ts";
import { requests } from "./requests-de-formal.ts";
import { sync } from "./sync-de-formal.ts";
import { trash } from "./trash-de-formal.ts";
import { versions } from "./versions-de-formal.ts";
import { viewer } from "./viewer-de-formal.ts";

export const texts: WindowTexts = {
  bills,
  dialogs,
  editor,
  exporting,
  files,
  frame,
  handed,
  importing,
  letters,
  mounts,
  note,
  notes: window,
  paper,
  paperwork,
  requests,
  sync,
  trash,
  versions,
  viewer,
};
