import type { ProblemError } from "@stube/sdk";
import { upload } from "./upload-en.ts";

/** The earlier saves of a file, in English. */
export const versions = {
  title: "Versions",
  one: "Version",
  previous: "Previous save",
  loading: "Loading versions",
  close: "Close",
  cancel: "Cancel",
  back: "Back",
  tryAgain: "Try again",
  refresh: "Refresh history",
  more: "Show more versions",
  /** The contents the file has now. */
  now: "Current",
  show: "Show",
  showOf: (what: string) => `Show: ${what}`,
  kept: "All versions are kept and use storage.",
  keptOne: "Files keeps one previous save.",
  none: "No earlier versions yet.",
  noPrevious: "No previous save yet.",
  nothing: "There are no versions of this note that you can see.",
  saved: "Saved",
  savedAt: (date: string, by: string | undefined) =>
    `Saved ${date}${by ? ` by ${by}` : ""}`,
  replacedAt: (date: string) => `Replaced ${date}`,
  /** Who saved it, where that person is not in the household any more. */
  left: "someone who left",
  today: "Today",
  /** Several saves one after the other: when they were, and who made them. */
  sitting: (when: string, by: string | undefined) =>
    by ? `${when}, ${by}` : when,
  until: (date: string) => `Until ${date}`,
  saves: (count: number) => `${String(count)} saves`,
  savesOf: (sitting: string) => `Saves: ${sitting}`,
  before: (saved: string) => `Before this: ${saved}`,
  restore: {
    action: "Restore",
    previous: "Restore previous save",
    undo: "Undo restore",
    askPrevious: "Restore previous save?",
    askUndo: "Undo this restore?",
    /** Before and after the name of the file. */
    about: [
      "If you restore this version, anyone with access to",
      " will see it. The current contents are kept as a version.",
    ],
    aboutPrevious: [
      "Anyone with access to",
      " will see the restored contents. The current contents will become the previous save.",
    ],
    done: "Version restored.",
    donePrevious: "Previous save restored.",
    undone: "Restore undone.",
  },
  problems: {
    gone: "History is no longer available.",
    unread: "Could not load earlier saves.",
    moreUnread: "Could not load more versions.",
    changed: "The file changed. Refresh history before restoring.",
    full: (problem: ProblemError): string =>
      `${
        problem.extensions["scope"] === undefined
          ? "Storage is full."
          : upload.noSpace(problem)
      } Nothing was changed.`,
    unsure: "Could not confirm the restore. Try again.",
  },
  /** The text of one version. */
  text: {
    label: "Text of this version",
    loading: "Loading version",
    gone: "This version is no longer available.",
    unread: "Could not load this version.",
    notShown: "This version can't be shown here. You can still restore it.",
    empty: "This version is empty.",
  },
};

export type VersionsTexts = typeof versions;
