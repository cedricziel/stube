/** The words of a shared photo, in the visitor's language. */
const en = {
  photo: "Shared photo",
  download: "Download",
  smaller: "This is a smaller copy of the photo.",
  opening: "Opening the photo…",
  notReady: "This photo is not ready yet.",
  gone: "This photo is no longer shared. Ask the person who sent you the link for a new one.",
  failed: "The photo did not load.",
  unshowable:
    "This photo can't be shown. Ask the person who sent you the link to send the photo another way.",
  again: "Try again",
};

const de: typeof en = {
  photo: "Geteiltes Foto",
  download: "Herunterladen",
  smaller: "Das ist eine kleinere Kopie des Fotos.",
  opening: "Foto wird geöffnet …",
  notReady: "Dieses Foto ist noch nicht fertig.",
  gone: "Dieses Foto wird nicht mehr geteilt. Bitte die Person, die dir den Link geschickt hat, um einen neuen.",
  failed: "Das Foto konnte nicht geladen werden.",
  unshowable:
    "Dieses Foto kann nicht angezeigt werden. Bitte die Person, die dir den Link geschickt hat, dir das Foto anders zu schicken.",
  again: "Noch einmal versuchen",
};

export const linkTexts = (locale: string): typeof en =>
  /^de(-|$)/i.test(locale) ? de : en;
