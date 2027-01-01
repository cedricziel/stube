import type { HandedTexts } from "./handed-en.ts";

const files = (count: number): string =>
  count === 1 ? "1 Datei" : `${String(count)} Dateien`;

const why = (count: number, reason: "expired" | "unreadable" | "unsaved") => {
  const one = count === 1;
  if (reason === "expired") return one ? "ist abgelaufen" : "sind abgelaufen";
  return `${one ? "konnte" : "konnten"} nicht ${reason === "unreadable" ? "gelesen" : "gespeichert"} werden`;
};

/** Shared links and saving shared files in German; `handed-de-formal.ts` has what differs. */
export const handed: HandedTexts = {
  link: {
    none: "Diese Dateien lassen sich über diesen Link nicht herunterladen.",
    some: "Einige Dateien lassen sich über diesen Link nicht herunterladen und fehlen im ZIP.",
    unsure:
      "Im ZIP fehlen vielleicht einige Dateien. Eine Liste im ZIP nennt sie.",
    empty: "In diesem Ordner ist nichts geteilt.",
    files: "Dateien in diesem Ordner",
    previous: "Vorherige Datei",
    next: "Nächste Datei",
  },
  save: {
    title: "In „Dateien“ speichern",
    again: (count, reason) =>
      `${count === 1 ? "1 geteilte Datei" : `${String(count)} geteilte Dateien`} ${why(count, reason)}. Teile sie in der anderen App noch einmal mit der App „Dateien“.`,
    nothing: "Nichts zu speichern",
    nothingAbout:
      "Teile Dateien aus einer anderen App mit der App „Dateien“, um sie hier zu speichern.",
    nothingLeft: "Nichts mehr zu speichern",
    openFiles: "„Dateien“ öffnen",
    what: (count, names) => `${files(count)}: ${names}`,
    choose: "Wähle einen Ordner zum Speichern.",
    here: "Hier speichern",
    saving: (count, folder, done) =>
      `${files(count)} ${count === 1 ? "wird" : "werden"} in „${folder}“ gespeichert, ${String(done)} fertig.`,
    failed: (count, folder) =>
      `${files(count)} ${count === 1 ? "konnte" : "konnten"} nicht in „${folder}“ gespeichert werden.`,
    saved: (count, folder) =>
      `${files(count)} ${count === 1 ? "wurde" : "wurden"} in „${folder}“ gespeichert.`,
    noneSaved: "Es wurde nichts gespeichert.",
    tryNamed: (name) => `„${name}“ noch einmal versuchen`,
    done: "Gespeichert",
    cancelled: "Abgebrochen",
    uploaded: (name) => `„${name}“ hochgeladen`,
    cancelRest: "Rest abbrechen",
    another: "Anderen Ordner wählen",
    close: "Fertig",
    openFolder: "Ordner öffnen",
  },
};
