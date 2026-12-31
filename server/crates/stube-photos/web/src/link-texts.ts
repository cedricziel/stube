/** The words of a shared photo, in the visitor's language. */
const en = {
  photo: "Shared photo",
  download: "Download",
  opening: "Opening the photo…",
  notReady: "This photo is not ready yet.",
  gone: "This photo is no longer shared.",
  failed: "The photo did not load.",
  unshowable: "This photo can't be shown.",
  again: "Try again",
};

const de: typeof en = {
  photo: "Geteiltes Foto",
  download: "Herunterladen",
  opening: "Foto wird geöffnet …",
  notReady: "Dieses Foto ist noch nicht fertig.",
  gone: "Dieses Foto wird nicht mehr geteilt.",
  failed: "Das Foto konnte nicht geladen werden.",
  unshowable: "Dieses Foto kann nicht angezeigt werden.",
  again: "Noch einmal versuchen",
};

export const linkTexts = (locale: string): typeof en =>
  /^de(-|$)/i.test(locale) ? de : en;
