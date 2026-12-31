import type { PaperTexts } from "./paper-en.ts";

const OPEN = "Lade sie herunter, um sie zu öffnen.";
const page = (number: number, of: number): string =>
  `Seite ${String(number)} von ${String(of)}`;

/** The pages of a PDF and the words of an office document, in German; `paper-de-formal.ts` has what differs. */
export const paper: PaperTexts = {
  trouble: {
    protected: `Diese PDF-Datei ist mit einem Passwort geschützt. ${OPEN}`,
    broken: `Diese Datei ist beschädigt oder keine PDF-Datei. ${OPEN}`,
    slow: `Es dauert zu lange, diese PDF-Datei anzuzeigen. ${OPEN}`,
    long: `Diese PDF-Datei hat zu viele Seiten, um sie hier anzuzeigen. ${OPEN}`,
  },
  tools: "PDF",
  pages: "Seiten",
  page,
  wordless: (number, of) => `${page(number, of)}, ein Bild ohne Text`,
  loadingPage: (number) => `Seite ${String(number)} wird geladen`,
  pageFailed: "Diese Seite konnte nicht angezeigt werden.",
  previous: "Vorherige Seite",
  next: "Nächste Seite",
  smaller: "Verkleinern",
  larger: "Vergrößern",
  zoomed: (percent) => `Zoom ${String(percent)} Prozent`,
  fit: (percent) => `An die Breite anpassen, jetzt ${String(percent)} Prozent`,
  // The sign stays beside the number on a narrow phone.
  percent: (percent) => `${String(percent)}\u00a0%`,
  linkTo: (address) => `Link zu ${address}`,
  open: (address) => `${address} öffnen`,
  without: {
    layout:
      "Hier steht nur der Text. Lade die Datei herunter, um auch Layout und Bilder zu sehen.",
    formulas:
      "Hier stehen nur die Werte. Lade die Datei herunter, um auch Formeln und Diagramme zu sehen.",
  },
  cut: "Die Datei ist zu lang, um sie ganz anzuzeigen. Hier steht nur ihr Anfang.",
  emptySheet: "Dieses Tabellenblatt ist leer.",
  goesOn:
    "Hier geht das Dokument weiter. Lade die Datei herunter, um den Rest zu lesen.",
};
