/** What the page says while somebody writes in a note, in English. */
export const write = {
  format: "Format",
  heading: "Heading",
  list: "List",
  checkbox: "Checkbox",
  table: "Table",
  quote: "Quote",
  code: "Code",
  picture: "Picture",
  noteLink: "Link to a note",
  today: "Today's date",
  bold: "Bold",
  italic: "Italic",
  link: "Link",
  /** The signs of the buttons for a heading, bold and italic words. */
  signs: { heading: "H", bold: "B", italic: "I" },
  /** What a button does and the key for it. */
  tip: (what: string, key: string) => `${what} (Ctrl or Cmd + ${key})`,
  offers: {
    note: "Notes to link to",
    picture: "Pictures in this notebook",
    command: "What to insert",
  },
  fromDevice: "Picture from this device…",
  toAdd: "Pictures to add",
  noPicture: "No picture with this name in the notebook.",
  tagged: (tag: string) => `Notes with #${tag}`,
  open: (what: string) => `Open ${what}`,
  /** A picture on its way into the note. */
  coming: {
    /** The name of a picture without one, in a note without a title. */
    unnamed: "Picture",
    label: "Uploading",
    uploading: (names: string) => `Uploading ${names}`,
    percent: (name: string, percent: number) =>
      `Uploading ${name}${percent ? `, ${String(percent)}%` : ""}`,
    missing: (name: string, why: string) =>
      `${name} is not in the note. ${why}`,
    there: (name: string) => `${name} is in the note.`,
    again: "Try again",
    remove: "Remove",
    notLinked: (name: string, note: string, why: string) =>
      `${name} is uploaded, but its link is not in ${note}: ${why}`,
    noteUnread: "The note could not be read.",
  },
};

export type WriteTexts = typeof write;
