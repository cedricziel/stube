const files = (count: number): string =>
  count === 1 ? "1 file" : `${String(count)} files`;

const WHY = {
  expired: "expired",
  unreadable: "could not be read",
  unsaved: "could not be saved",
};

/** What a visitor with a link sees, and saving what another app shared, in English. */
export const handed = {
  link: {
    /** What the ZIP of the folder leaves out: all of it, some, or perhaps some. */
    none: "These files can't be downloaded from this link.",
    some: "Some files can't be downloaded from this link and are not in the ZIP.",
    unsure:
      "Some files may not be in the ZIP. The ZIP lists what was left out.",
    empty: "Nothing has been shared in this folder.",
    /** Going from one file of the folder to another. */
    files: "Files in this folder",
    previous: "Previous file",
    next: "Next file",
  },
  save: {
    title: "Save to Files",
    /** Files that need sharing again, and why. */
    again: (count: number, why: "expired" | "unreadable" | "unsaved") =>
      count === 1
        ? `1 shared file ${WHY[why]}. Share it to Files again from the other app.`
        : `${String(count)} shared files ${WHY[why]}. Share them to Files again from the other app.`,
    nothing: "Nothing to save",
    nothingAbout: "Share files to Files from another app to save them here.",
    nothingLeft: "Nothing left to save",
    openFiles: "Open Files",
    what: (count: number, names: string) => `${files(count)}: ${names}`,
    choose: "Choose a folder to save to.",
    here: "Save here",
    saving: (count: number, folder: string, done: number) =>
      `Saving ${files(count)} to ${folder}: ${String(done)} done.`,
    failed: (count: number, folder: string) =>
      `${files(count)} could not be saved to ${folder}.`,
    saved: (count: number, folder: string) =>
      `${files(count)} saved to ${folder}.`,
    noneSaved: "Nothing was saved.",
    tryNamed: (name: string) => `Try again: ${name}`,
    done: "Saved",
    cancelled: "Cancelled",
    uploaded: (name: string) => `${name} uploaded`,
    cancelRest: "Cancel remaining",
    another: "Choose another folder",
    close: "Done",
    openFolder: "Open folder",
  },
};

export type HandedTexts = typeof handed;
