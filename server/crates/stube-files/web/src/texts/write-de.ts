import type { WriteTexts } from "./write-en.ts";

/** What the page says while somebody writes in a note, in German. It never addresses the person. */
export const write: WriteTexts = {
  format: "Formatieren",
  heading: "Überschrift",
  list: "Liste",
  checkbox: "Checkliste",
  table: "Tabelle",
  quote: "Zitat",
  code: "Code",
  picture: "Bild",
  noteLink: "Link zu einer Notiz",
  today: "Heutiges Datum",
  bold: "Fett",
  italic: "Kursiv",
  link: "Link",
  signs: { heading: "Ü", bold: "F", italic: "K" },
  tip: (what, key) => `${what} (Strg oder Cmd + ${key})`,
  offers: {
    note: "Notizen zum Verlinken",
    picture: "Bilder in diesem Notizbuch",
    command: "Einfügen",
  },
  fromDevice: "Bild von diesem Gerät …",
  toAdd: "Bilder zum Hinzufügen",
  noPicture: "Im Notizbuch gibt es kein Bild mit diesem Namen.",
  tagged: (tag) => `Notizen mit #${tag}`,
  open: (what) => `„${what}“ öffnen`,
  coming: {
    unnamed: "Bild",
    label: "Wird hochgeladen",
    uploading: (names) => `Wird hochgeladen: ${names}`,
    percent: (name, percent) =>
      `Wird hochgeladen: ${name}${percent ? `, ${String(percent)} %` : ""}`,
    missing: (name, why) => `${name} ist nicht in der Notiz. ${why}`,
    there: (name) => `${name} ist in der Notiz.`,
    again: "Noch einmal versuchen",
    remove: "Entfernen",
    notLinked: (name, note, why) =>
      `${name} ist hochgeladen, aber der Link dazu steht nicht in „${note}“: ${why}`,
    noteUnread: "Die Notiz konnte nicht gelesen werden.",
  },
};
