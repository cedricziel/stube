/** A file that is shown on its own, in English. What a PDF and a document say is in `paper-en.ts`. */
export const viewer = {
  close: "Close preview",
  download: "Download",
  share: "Share",
  shareNamed: (name: string) => `Share ${name}`,
  shareClose: "Close",
  /** What the button shows next: the text as typed, or what is made of it. */
  source: "Source",
  formatted: "Formatted",
  table: "Table",
  stopped: {
    unplayable: "This browser can't play this file. Download it to open it.",
    soundOnly:
      "This browser can only play the sound of this video. Download it to watch it.",
    lost: "This preview could not be loaded. Try again or download the file.",
    again: "Retry preview",
  },
  unread: "This preview could not be loaded. Download the file to open it.",
  unformatted:
    "This note is too long or too complex to format. This is its text as typed.",
  reading: "Reading the text…",
  preparing: "Preparing the picture…",
  pdfFailed: "This PDF could not be shown. Download it to open it.",
  /** A recording that a link cannot stream. */
  tooLarge: {
    title: "Too large to play here",
    video: "Download to watch",
    audio: "Download to listen",
  },
  unavailable: "This file is on a disk that is not available right now.",
  pdfTooLarge: "This PDF is too large to show here. Download it to open it.",
  notShown: "This file can't be shown here. Download it to open it.",
  notInDownload: (name: string) =>
    `What you typed last is not saved, so it is not in the download of ${name}.`,
  saved: (name: string) => `Saved ${name}.`,
};

export type ViewerTexts = typeof viewer;
