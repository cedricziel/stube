import type { ProblemError } from "@stube/sdk";
import { upload } from "./upload-en.ts";

const pages = (count: number): string =>
  count === 1 ? "1 page" : `${String(count)} pages`;

/** Sender, date and amount of a file, and the dialog that adds a letter, in English. */
export const paperwork = {
  title: "Paperwork",
  cancel: "Cancel",
  fields: {
    sender: "Sender",
    /** The day that the letter itself names. */
    date: "Date on it",
    amount: "Amount",
    currency: "Currency",
    /** The server guessed the value from the words in the file. */
    suggested: "Suggested",
    noAmount: (example: string) => `Enter an amount such as ${example}.`,
    /** How an amount was read that people write in two ways. */
    readAs: (amount: string) => `This is ${amount}.`,
  },
  /** Why nothing was saved. */
  refused: {
    /** `now`: what somebody else wrote, or null when they removed all of it. */
    overtaken: (now: string | null) =>
      `Someone else changed this meanwhile. It now says: ${now ?? "nothing"}. Save again to replace it with yours.`,
    forbidden: "You can no longer change this file. Nothing was saved.",
    gone: "This file is no longer available. Nothing was saved.",
    unsure: "Could not confirm that it was saved. Try again.",
    /** The server's own words for anything else. */
    other: (why: string) => why,
  },
  /** In Details of a file. */
  details: {
    save: "Save",
    edit: "Edit",
    add: "Add sender, date and amount",
    remove: "Remove from paperwork",
    saved: "Saved.",
    removed: "Removed. The file is still here.",
    undo: "Undo",
    undone: "Undone.",
    kept: "Someone else added values meanwhile. They were kept.",
    gone: "This file is no longer available.",
  },
  /** Adding a letter from its photos or as a PDF. */
  letter: {
    title: "Add paperwork",
    about:
      "Photograph each page of a letter, or choose a PDF from a scanner. The photos become one PDF without place and camera data. The photos themselves are not changed or deleted.",
    /** The name proposed for the file, without its ending. */
    named: (day: string) => `Letter ${day}`,
    pages: "Pages",
    page: (number: number) => `Page ${String(number)}`,
    up: (number: number) => `Move page ${String(number)} up`,
    down: (number: number) => `Move page ${String(number)} down`,
    remove: (number: number) => `Remove page ${String(number)}`,
    removePdf: "Remove",
    choose: "Choose photos or a PDF",
    addPages: "Add pages",
    has: (count: number) => `The letter has ${pages(count)}.`,
    moved: (from: number, to: number) =>
      `Page ${String(from)} is now page ${String(to)}.`,
    pageRemoved: (number: number, left: number) =>
      `Page ${String(number)} was removed. The letter has ${pages(left)}.`,
    pdfAlone:
      "A PDF is a letter of its own. Add it alone, without pictures or another PDF.",
    noPicture: (file: string) =>
      `${file} is not a picture this device can show, so it was left out.`,
    tooMany: (most: number) =>
      `A letter has at most ${String(most)} pages. The pictures after that were left out.`,
    tooLarge:
      "These photos are over 100 MiB together. Remove some pages and add them as a second letter.",
    name: "Name",
    noName: "Enter a name.",
    badName: "A name can't contain / or \\.",
    optional: "Optional. Search finds the letter by these too.",
    findingFolder: "Finding the folder",
    folder: "Folder",
    noFolder: "Choose a folder.",
    folderFailed: (folder: string) => `${folder} could not be opened.`,
    otherFolder: "Choose another folder",
    onlyYou: "Only you can see what's in here",
    whoUnknown: "Not known yet who can see what's in here",
    /** `null`: the server gave no answer. */
    notMade: (folder: string, why: string | null) =>
      why === null
        ? `The folder ${folder} could not be made. The connection was lost.`
        : `The folder ${folder} could not be made: ${why}`,
    /** `notMade` when there is no room for it. */
    notMadeFull: (folder: string, problem: ProblemError): string =>
      `The folder ${folder} could not be made. ${upload.noSpace(problem)}`,
    folderThere: (folder: string) =>
      `There is a folder ${folder} already. Check who can see it, then add the letter again.`,
    add: "Add letter",
    added: (name: string, place: string) => `${name} is in ${place}.`,
    /** The letter is there, but not what was typed. `typed`: there was something to save. */
    notNoted: (name: string, typed: boolean) =>
      `${name} is saved, but ${
        typed
          ? "not its sender, date and amount. Add them in Details."
          : "not marked as paperwork yet. Add a sender, date or amount in Details."
      }`,
    tryAgain: "Try again",
    gone: (name: string) => `${name} is no longer available.`,
    othersKept: (name: string) =>
      `${name} has other values already. They were kept.`,
    noted: (name: string, typed: boolean) =>
      typed
        ? `Sender, date and amount of ${name} are saved.`
        : `${name} is marked as paperwork.`,
  },
};

export type PaperworkTexts = typeof paperwork;
