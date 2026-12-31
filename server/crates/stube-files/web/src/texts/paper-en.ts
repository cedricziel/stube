import type { PdfTrouble } from "../pdf.ts";

const trouble: Record<PdfTrouble, string> = {
  protected: "This PDF is protected with a password. Download it to open it.",
  broken: "This PDF is damaged, or it is not a PDF. Download it to open it.",
  slow: "This PDF takes too long to show. Download it to open it.",
  long: "This PDF has too many pages to show here. Download it to open it.",
};

/** The pages of a PDF and the words of an office document, in English. They load with these. */
export const paper = {
  trouble,
  tools: "PDF",
  pages: "Pages",
  page: (number: number, of: number) =>
    `Page ${String(number)} of ${String(of)}`,
  /** A page that a screen reader finds no words on. */
  wordless: (number: number, of: number) =>
    `Page ${String(number)} of ${String(of)}, a picture without text`,
  loadingPage: (number: number) => `Loading page ${String(number)}`,
  pageFailed: "This page could not be shown.",
  previous: "Previous page",
  next: "Next page",
  smaller: "Zoom out",
  larger: "Zoom in",
  zoomed: (percent: number) => `Zoom ${String(percent)} percent`,
  fit: (percent: number) => `Fit to width, now ${String(percent)} percent`,
  percent: (percent: number) => `${String(percent)}%`,
  /** `address` is a web address or an email address. */
  linkTo: (address: string) => `Link to ${address}`,
  open: (address: string) => `Open ${address}`,
  without: {
    layout: "Text only. Download the file for its layout and pictures.",
    formulas: "Values only. Download the file for its formulas and charts.",
  },
  cut: "It is too long to show in full: you see its beginning.",
  emptySheet: "This sheet is empty.",
  goesOn: "The document goes on here. Download the file to read the rest.",
};

export type PaperTexts = typeof paper;
