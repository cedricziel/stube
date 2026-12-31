/** The list of all letters and bills, and adding their details one after the other, in English. */
export const letters = {
  tryAgain: "Try again",
  year: "Year",
  allYears: "All years",
  /** Only letters without sender, date and amount. */
  bare: "Without details",
  search: "Search paperwork",
  example: "Sender, amount or words",
  download: "Download list",
  /** The apps cannot save the list. */
  inBrowser: "To download this list, open Files in a browser.",
  /** `download`: the page offers one. `year`: one is chosen already. */
  cut: (most: number, download: boolean, year: boolean) =>
    `${download ? "The list and the download hold" : "The list holds"} only the ${String(most)} best matches.${year ? "" : " Pick a year to see fewer."}`,
  done: {
    title: "All done",
    about: "Every letter has a sender, a date or an amount.",
  },
  nothing: {
    title: "Nothing found",
    about: "Try another year or other words.",
  },
  none: {
    title: "No paperwork yet",
    about:
      "Letters that you add with Add paperwork are listed here. For any other file, add its sender, date or amount in Details.",
  },
  name: "Name",
  actions: "Actions",
  folder: "Folder",
  inFolder: (name: string) => `Show ${name} in its folder`,
  describe: "Add details",
  /** It holds the words of the button, for people who say what they press. */
  describeNamed: (name: string) => `Add details to ${name}`,
  restFailed: "The rest could not be loaded.",
  notSaved:
    "The list could not be read to its end, so no file was saved. Try again.",
  couldNotSave: "The list could not be saved. Try again.",
  tooLarge: (year: boolean): string =>
    year
      ? "The list is too large to save here. Open Files in a browser to download it."
      : "The list is too large to save here. Choose a year to make it smaller, or open Files in a browser to download it.",
  /** The name of the downloaded list, without its ending. */
  file: (year: string) => (year ? `Paperwork ${year}` : "Paperwork"),
  /** The first row of the downloaded list. */
  head: ["Name", "Folder", "Sender", "Date", "Amount", "Currency", "Link"],
  /** The form for one letter after the other. */
  form: {
    title: "Add details",
    last: "That was the last letter in this list without details.",
    refused:
      "You can't add details to this letter. It may have changed meanwhile.",
    unread: "This letter could not be loaded.",
    savedLast: "Saved. That was the last letter.",
    savedNext: (name: string) => `Saved. Next letter: ${name}`,
    nextFailed: "It was saved, but the next letter could not be loaded.",
    show: "Show the letter",
    hide: "Hide the letter",
    opening: "Loading the letter",
    notShown: "The letter could not be shown.",
    picture: "Picture",
    close: "Close",
    next: "Save and next",
    sure: "Close without saving?",
    sureAbout: (name: string) => `What you typed for ${name} is not saved.`,
    keep: "Keep editing",
    leave: "Close without saving",
  },
};

export type LettersTexts = typeof letters;
