import { note as du } from "./note-de.ts";
import type { NoteTexts } from "./note-en.ts";
import { upload } from "./upload-de-formal.ts";

const PART = "weil Sie nicht das ganze Notizbuch öffnen können.";
const HERE = "Ihr Text ist noch hier.";

/** The page of a note in German with "Sie": only the texts that differ. */
export const note: NoteTexts = {
  ...du,
  upload,
  noEditor:
    "Der Editor konnte nicht geladen werden. Laden Sie die Seite neu, um zu schreiben.",
  status: {
    ...du.status,
    unkept:
      "Dieser Browser bewahrt ungespeicherten Text nicht auf. Lassen Sie diese Seite offen, bis die Notiz gespeichert ist.",
  },
  page: {
    ...du.page,
    unchanged:
      "Die Notiz ist unverändert. In Dateien können Sie sie öffnen oder herunterladen.",
  },
  pictures: {
    others: (names) =>
      `${names}: So eine Datei lässt sich in einer Notiz nicht anzeigen. Fügen Sie sie in Dateien hinzu.`,
    waiting: {
      move: "Einige Bilder sind noch nicht in dieser Notiz. Warten Sie auf die Bilder oder entfernen Sie sie, bevor Sie die Notiz verschieben.",
      delete:
        "Einige Bilder sind noch nicht in dieser Notiz. Warten Sie auf die Bilder oder entfernen Sie sie, bevor Sie die Notiz löschen.",
    },
  },
  lost: {
    ...du.lost,
    unsaved:
      "Sie können dieses Notizbuch nicht mehr öffnen. Ihr Text ist nicht gespeichert.",
    title: "Sie können dieses Notizbuch nicht mehr öffnen",
  },
  save: {
    ...du.save,
    refused: (why) => `${why} Es wurde nichts gespeichert. ${HERE}`,
    undoConflict:
      "Jemand anderes hat diese Notiz geändert, deshalb bleibt der Text der anderen Person stehen.",
    undoRefused: (why) =>
      `Ihr Rückgängigmachen wurde nicht gespeichert. ${why}`,
    changedNoPlace: (title) =>
      `Jemand anderes hat „${title}“ inzwischen geändert, und Sie können in diesem Ordner keine Notizen hinzufügen. ${HERE}`,
    noNotebook: `Sie können in diesem Notizbuch keine Notizen mehr hinzufügen. ${HERE}`,
    noFolder: `Sie können in diesem Ordner keine Dateien hinzufügen. ${HERE}`,
    both: (title, other) =>
      `Jemand anderes hat „${title}“ inzwischen geändert. Der andere Text bleibt erhalten, und Ihrer steht in „${other}“.`,
    ownNotes: (title) =>
      `Ihr Text steht in „${title}“, in Ihren eigenen Notizen.`,
    resumed: (title) =>
      `Ihr noch nicht gespeicherter Text in „${title}“ ist jetzt gespeichert.`,
    copied: (name, home, updates) =>
      du.save.copied(name, home, updates).replace("Dein Text", "Ihr Text"),
    changedAlone: (name) =>
      `Jemand anderes hat „${name}“ geändert, seit Sie die Notiz geöffnet haben. Deshalb wurde nichts überschrieben. ${HERE} In ihrem Ordner können Sie keine Dateien hinzufügen. Speichern Sie eine Kopie in Ihrem eigenen Ordner „Notes“.`,
    changedCopied: (name, copy, updates) =>
      `Jemand anderes hat „${name}“ geändert, seit Sie die Notiz geöffnet haben. Deshalb wurde nichts überschrieben. Ihr Text ist als „${copy}“ gespeichert.${updates ? ` „Notiz speichern“ ändert ab jetzt „${copy}“.` : ""}`,
    unsure: `Stube hat das Speichern nicht bestätigt. ${HERE} Wählen Sie „Notiz speichern“, um es noch einmal zu versuchen.`,
    maybe: (title) =>
      `Ihr Text ist vielleicht schon in „${title}“, aber Stube hat das nie bestätigt. Er ist noch hier, in der Liste der Notizen.`,
    gone: "Sie können diese Notiz nicht mehr öffnen.",
    viewOnly: "Sie können diese Notiz ansehen, aber nicht ändern.",
    full: (problem) =>
      problem.extensions["scope"] === undefined
        ? du.save.full(problem)
        : upload.noSpace(problem),
  },
  rescue: {
    ...du.rescue,
    line: (title) =>
      `Sie können die Notiz „${title}“ nicht mehr öffnen. Ihr nicht gespeicherter Text ist noch hier.`,
    title: "Ihr nicht gespeicherter Text",
    about: (title) =>
      `Sie können die Notiz „${title}“ nicht mehr öffnen. Dieser Text ist nur auf diesem Gerät.`,
    maybeLine: (title) =>
      `Stube hat Ihre neue Notiz „${title}“ nie bestätigt. Ihr Text ist noch hier.`,
    maybeAbout: (title) =>
      `Ihr Text ist vielleicht schon in „${title}“, aber Stube hat das nie bestätigt. Suchen Sie diese Notiz, bevor Sie den Text noch einmal speichern.`,
    text: "Ihr Text",
    copied: "Ihr Text ist kopiert. Er bleibt auch auf diesem Gerät.",
    notCopied:
      "Der Text konnte nicht kopiert werden. Markieren Sie ihn hier und kopieren Sie ihn selbst.",
    noNotes:
      "Sie können in diesem Notizbuch keine Notizen hinzufügen. Wählen Sie ein anderes.",
    unsure: `Stube hat das nicht bestätigt. ${HERE} Versuchen Sie es noch einmal.`,
  },
  notDeleted: (title) =>
    `„${title}“ wurde nicht gelöscht. Versuchen Sie es noch einmal.`,
  ticks: {
    ...du.ticks,
    back: (why, count) =>
      `${why} ${count === 1 ? "Ihr Häkchen wurde" : "Ihre Häkchen wurden"} nicht gespeichert.`,
  },
  rename: {
    ...du.rename,
    unchecked: `Links zu dieser Notiz ändern sich nicht, ${PART}`,
    uncheckedNow: `Links zu dieser Notiz haben sich nicht geändert, ${PART}`,
  },
};
