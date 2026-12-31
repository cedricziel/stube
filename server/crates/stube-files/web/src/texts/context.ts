import { getContext, setContext } from "svelte";
import type { BillsTexts } from "./bills-en.ts";
import type { DialogTexts } from "./dialogs-en.ts";
import type { EditorTexts } from "./editor-en.ts";
import type { ExportTexts } from "./export-en.ts";
import type { FilesTexts } from "./files-en.ts";
import type { FrameTexts } from "./frame-en.ts";
import type { HandedTexts } from "./handed-en.ts";
import type { ImportTexts } from "./import-en.ts";
import type { LettersTexts } from "./letters-en.ts";
import type { MountsTexts } from "./mounts-en.ts";
import type { NoteTexts } from "./note-en.ts";
import type { NotesTexts } from "./notes-en.ts";
import type { PaperTexts } from "./paper-en.ts";
import type { PaperworkTexts } from "./paperwork-en.ts";
import type { RequestsTexts } from "./requests-en.ts";
import type { SyncTexts } from "./sync-en.ts";
import type { TrashTexts } from "./trash-en.ts";
import type { VersionsTexts } from "./versions-en.ts";
import type { ViewerTexts } from "./viewer-en.ts";

/** The texts of a window that is not in English, by the part of it that shows them. */
export interface WindowTexts {
  readonly note: NoteTexts;
  readonly notes: NotesTexts;
  readonly versions: VersionsTexts;
  readonly bills: BillsTexts;
  readonly dialogs: DialogTexts;
  readonly editor: EditorTexts;
  readonly exporting: ExportTexts;
  readonly files: FilesTexts;
  readonly frame: FrameTexts;
  readonly handed: HandedTexts;
  readonly importing: ImportTexts;
  readonly letters: LettersTexts;
  readonly mounts: MountsTexts;
  readonly paper: PaperTexts;
  readonly paperwork: PaperworkTexts;
  readonly requests: RequestsTexts;
  readonly sync: SyncTexts;
  readonly trash: TrashTexts;
  readonly viewer: ViewerTexts;
}

/**
 * Files and Notes are two windows of one bundle, and only one of them may be translated yet. So
 * each window hands its texts to the components inside it, and none reads them from the bundle.
 */
const TEXTS = Symbol("files-texts");

export const provideTexts = (texts: WindowTexts): WindowTexts =>
  setContext(TEXTS, texts);

/** The texts of the window a component is in; unset in English. Call it while the component starts. */
export const windowTexts = (): WindowTexts | undefined =>
  getContext<WindowTexts | undefined>(TEXTS);
