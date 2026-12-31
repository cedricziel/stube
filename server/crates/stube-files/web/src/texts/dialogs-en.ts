/** The dialogs for a name and for a folder, in English. */
export const dialogs = {
  name: "Name",
  enterName: "Enter a name.",
  badName: "A name can't contain / or \\.",
  taken: "Something with this name is already here.",
  cancel: "Cancel",
  /** Why a name was refused, in the server's own words. */
  refused: (why: string) => why,
  /** Nothing came back from the server. */
  noAnswer: "Check your connection and try again.",
  destination: "Destination",
  up: "Up",
  spaces: "Spaces",
  home: "Home",
  openingSpace: "Opening space…",
  loading: "Loading…",
  noFolders: "No folders here.",
  /** The folders could not be read. */
  unread: (why: string) => why,
};

export type DialogTexts = typeof dialogs;
