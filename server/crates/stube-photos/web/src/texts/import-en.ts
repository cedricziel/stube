/**
 * The texts of the dialog that imports an exported library, fetched with it. What the import itself
 * finds about single files is worded where it is found.
 */
import type { NoteKey } from "../library-notes.ts";
import { photosTexts } from "./index.ts";

const number = new Intl.NumberFormat("en");
const things = (count: number, one: string, many = `${one}s`): string =>
  `${number.format(count)} ${count === 1 ? one : many}`;
const is = (count: number): string => (count === 1 ? "is" : "are");

export interface NoteTexts {
  readonly fixed: Readonly<Record<NoteKey, string>>;
  readonly trashedWith: (name: string) => string;
  readonly notAdded: (count: number) => string;
  readonly notThere: (count: number) => string;
}

export const importEn = {
  locale: "en",
  title: "Import an exported library",
  folder: "Export folder",
  zips: "Export ZIP files",
  intro:
    "Choose the photo library you downloaded: the unpacked folder, or all of its ZIP files together. Dates, places, captions and albums come along.",
  private:
    "It is read on this computer. Nothing is stored in Stube until you confirm.",
  reading: "Reading the export",
  checking: "Checking what is already in Stube",
  importing: "Importing",
  filling: "Waiting for Photos and filling albums",
  progress: (done: number, total: number): string =>
    `${number.format(done)} of ${number.format(total)}`,
  keepOpen:
    "You can close this dialog. Keep this browser tab open until the import is done.",
  found: {
    photos: "Photos",
    videos: "Videos",
    albums: "Albums",
    fresh: "New",
    known: "Already in Stube",
    copies: "Identical copies",
  },
  andMore: (names: string, more: number): string =>
    `${names} and ${number.format(more)} more`,
  albumList: (count: number): string => `Albums (${number.format(count)})`,
  albumHolds: (count: number): string => things(count, "item"),
  addedToYours: "added to your album of this name",
  unreadable: (names: string, count: number): string =>
    `${names} could not be read, so this import is not complete. Download ${count === 1 ? "it again as a ZIP file" : "them again as ZIP files"}, then choose all parts together. Keep your old library until then.`,
  absent: (names: string, count: number): string =>
    `${names} ${is(count)} not in this selection. Keep your old library until all parts are imported.`,
  refused: (count: number, finished: boolean): string =>
    `${things(count, "file")} ${finished ? (count === 1 ? "was not" : "were not") : "cannot be"} imported. The names are under Needs attention.`,
  broken: (count: number): string =>
    `${things(count, "description")} in this selection could not be read. Dates, places, captions or an album title may be missing. Keep your old library, or look the files up under Needs attention.`,
  undetailed: (count: number): string =>
    `${things(count, "item")} already in Stube ${count === 1 ? "does" : "do"} not have ${count === 1 ? "its" : "their"} details from the export. The reasons are under Needs attention.`,
  orphans: (count: number): string =>
    `${things(count, "description")} in this selection certainly ${count === 1 ? "fits" : "fit"} no picture. A part may be missing, or the export cut off a long name. The names are under Needs attention.`,
  attention: (count: number): string =>
    `Needs attention (${number.format(count)})`,
  more: (count: number): string =>
    `${things(count, "more item")} in the receipt.`,
  unfinished: "Some items are not done yet.",
  incomplete: "The import ended, but it is not complete.",
  look: "Everything is done. Look at what needs attention.",
  done: "Everything is done.",
  receiptPartly: "The receipt lists only what could be read.",
  receiptAll: (count: number): string =>
    `The receipt accounts for all ${things(count, "file")} in this selection.`,
  stopped: "The import stopped. What was imported stays.",
  continueHint: "Continue now, or choose the same export again later.",
  allThere: (leftOut: boolean): string =>
    `${leftOut ? "Everything that is not left out" : "Everything in this selection"} is already in Stube.`,
  onlyYou:
    "Only you can see the imported photos and albums. Sharing is not carried over.",
  trash: (count: number): string =>
    `${things(count, "item")} from the trash will be left out.`,
  archived: (count: number): string =>
    `${things(count, "archived item")} will be imported like the others.`,
  others: (count: number): string =>
    `${things(count, "item")} of a type Photos cannot show will be kept in Files.`,
  leftOut: (count: number): string =>
    `${things(count, "other file")} will be left out.`,
  shared: (count: number): string =>
    `${things(count, "item")} that you see in Stube ${is(count)} not stored in your own space, for example because others share ${count === 1 ? "it" : "them"} with you or because ${count === 1 ? "it lies" : "they lie"} on an external drive. You get your own copy.`,
  joins: (count: number): string =>
    `${things(count, "album")} will be added to ${count === 1 ? "an album" : "albums"} you already have with the same name.`,
  detailing: (count: number): string =>
    `${things(count, "item")} already in Stube will get a file with ${count === 1 ? "its" : "their"} details from the export. Photos uses it only for what is missing.`,
  known:
    "Photos already in Stube are not sent again or replaced. They still join their albums.",
  stop: "Stop",
  close: "Close",
  chooseZips: "Choose ZIP files",
  chooseFolder: "Choose folder",
  tryAgain: "Try again",
  another: "Choose another export",
  save: "Save receipt",
  continue: "Continue",
  start: (count: number, size: string): string =>
    `Import ${things(count, "item")} (${size})`,
  addDetails: (count: number): string =>
    `Add details to ${things(count, "item")}`,
  fill: "Fill albums",
  finish: "Done",
  csv: { file: "File", result: "Result", note: "Note" },
  /** How the sentences of `library-notes.ts` are said; English says them as they are. */
  notes: undefined as NoteTexts | undefined,
};

export type ImportTexts = typeof importEn;

/** These texts for the window a component is in; call it while the component is set up. */
export const importTexts = (): ImportTexts => photosTexts().imports ?? importEn;
