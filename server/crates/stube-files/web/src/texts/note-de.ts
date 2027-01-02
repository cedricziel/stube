import type { NoteTexts } from "./note-en.ts";
import { upload } from "./upload-de.ts";
import { write } from "./write-de.ts";

/** Also after "in". */
const notes = (count: number): string =>
  count === 1 ? "1 Notiz" : `${String(count)} Notizen`;

const PART = "weil du nicht das ganze Notizbuch öffnen kannst.";
const HERE = "Dein Text ist noch hier.";

/** The page of a note in German with "du"; `note-de-formal.ts` has what differs with "Sie". */
export const note: NoteTexts = {
  write,
  upload,
  new: "Neue Notiz",
  note: "Notiz",
  back: "Zurück zu den Notizen",
  opening: "Notiz wird geöffnet",
  empty: "Diese Notiz ist leer",
  status: {
    offline: "Nicht gespeichert: keine Verbindung",
    failed: "Nicht gespeichert",
    saving: "Wird gespeichert …",
    notYet: "Noch nicht gespeichert",
    saved: "Gespeichert",
    unkept:
      "Dieser Browser bewahrt ungespeicherten Text nicht auf. Lass diese Seite offen, bis die Notiz gespeichert ist.",
  },
  noConnection: "Es gibt keine Verbindung.",
  links: {
    outsideBook:
      "Dieser Link führt aus dem Notizbuch heraus. Deshalb wird er nicht geöffnet.",
    outsideFolder:
      "Dieser Link führt aus dem Ordner heraus. Deshalb wird er nicht geöffnet.",
    noFile: (name) => `Hier gibt es keine Datei „${name}“.`,
    noNote: (name) => `Hier gibt es keine Notiz „${name}“.`,
  },
  noEditor:
    "Der Editor konnte nicht geladen werden. Lade die Seite neu, um zu schreiben.",
  page: {
    tooLong: "Diese Notiz ist zu lang, um sie hier zu zeigen",
    notText: "Diese Notiz lässt sich nicht als Text anzeigen",
    unchanged:
      "Die Notiz ist unverändert. In Dateien kannst du sie öffnen oder herunterladen.",
    openInFiles: "In Dateien öffnen",
    textOf: (title) => `Text von „${title}“`,
    textOfNew: "Text der neuen Notiz",
    firstLine: "Die erste Zeile ist der Name",
    write: "Text schreiben, oder / für mehr",
  },
  menu: {
    more: "Weitere Aktionen",
    picture: "Bild hinzufügen",
    rename: "Umbenennen",
    nameFile: (name) => `Datei „${name}“ nennen`,
    move: "Verschieben",
    versions: "Versionen",
    finished: "Fertigen Text anzeigen",
    markdown: "Markdown anzeigen",
    delete: "Löschen",
  },
  pictures: {
    others: (names) =>
      `${names}: So eine Datei lässt sich in einer Notiz nicht anzeigen. Füge sie in Dateien hinzu.`,
    waiting: {
      move: "Einige Bilder sind noch nicht in dieser Notiz. Warte auf sie oder entferne sie, bevor du die Notiz verschiebst.",
      delete:
        "Einige Bilder sind noch nicht in dieser Notiz. Warte auf sie oder entferne sie, bevor du die Notiz löschst.",
    },
  },
  lost: {
    unsaved:
      "Du kannst dieses Notizbuch nicht mehr öffnen. Dein Text ist nicht gespeichert.",
    title: "Du kannst dieses Notizbuch nicht mehr öffnen",
    about: "Vielleicht wird es nicht mehr geteilt, oder es wurde entfernt.",
  },
  action: {
    save: "Notiz speichern",
    copy: "Kopie in „Eigene Dateien“ speichern",
    discard: "Meine Änderungen verwerfen",
  },
  leave: {
    title: "Ohne Speichern verlassen?",
    saving: (name) => `„${name}“ wird noch gespeichert.`,
    stay: "Weiter bearbeiten",
    go: "Ohne Speichern verlassen",
  },
  save: {
    refused: (why) => `${why} Es wurde nichts gespeichert. ${HERE}`,
    undoConflict:
      "Jemand anderes hat diese Notiz geändert, deshalb bleibt dessen Text stehen.",
    undoRefused: (why) =>
      `Dein Rückgängigmachen wurde nicht gespeichert. ${why}`,
    reopen: (failure) => `${failure} „Neue Notiz“ öffnet ihn wieder.`,
    changedNoPlace: (title) =>
      `Jemand anderes hat „${title}“ inzwischen geändert, und du kannst in diesem Ordner keine Notizen hinzufügen. ${HERE}`,
    noNotebook: `Du kannst in diesem Notizbuch keine Notizen mehr hinzufügen. ${HERE}`,
    noFolder: `Du kannst in diesem Ordner keine Dateien hinzufügen. ${HERE}`,
    both: (title, other) =>
      `Jemand anderes hat „${title}“ inzwischen geändert. Der andere Text bleibt erhalten, und deiner steht in „${other}“.`,
    joined: (title) =>
      `Jemand anderes hat „${title}“ geändert. Diese Änderungen sind jetzt auch hier.`,
    ownNotes: (title) =>
      `Dein Text steht in „${title}“, in deinen eigenen Notizen.`,
    resumed: (title) =>
      `Dein noch nicht gespeicherter Text in „${title}“ ist jetzt gespeichert.`,
    saved: (name, moved) =>
      `„${name}“ ist gespeichert.${moved ? " Seit dem Öffnen wurde die Notiz umbenannt oder verschoben." : ""}`,
    copied: (name, home, updates) =>
      `Dein Text ist als „${name}“ gespeichert${home ? ", in „Eigene Dateien“ im Ordner „Notes“" : ""}.${updates ? " „Notiz speichern“ ändert ab jetzt diese Datei." : ""}`,
    changedAlone: (name) =>
      `Jemand anderes hat „${name}“ geändert, seit du die Notiz geöffnet hast. Deshalb wurde nichts überschrieben. ${HERE} In ihrem Ordner kannst du keine Dateien hinzufügen. Speichere eine Kopie in deinem eigenen Ordner „Notes“.`,
    changedCopied: (name, copy, updates) =>
      `Jemand anderes hat „${name}“ geändert, seit du die Notiz geöffnet hast. Deshalb wurde nichts überschrieben. Dein Text ist als „${copy}“ gespeichert.${updates ? ` „Notiz speichern“ ändert ab jetzt „${copy}“.` : ""}`,
    unsure: `Stube hat das Speichern nicht bestätigt. ${HERE} Wähle „Notiz speichern“, um es noch einmal zu versuchen.`,
    unsureWhy: "Stube hat das nicht bestätigt.",
    maybe: (title) =>
      `Dein Text ist vielleicht schon in „${title}“, aber Stube hat das nie bestätigt. Er ist noch hier, in der Liste der Notizen.`,
    gone: "Du kannst diese Notiz nicht mehr öffnen.",
    viewOnly: "Du kannst diese Notiz ansehen, aber nicht ändern.",
    full: (problem) =>
      problem.extensions["scope"] === undefined
        ? "Es ist nicht genug Speicherplatz frei."
        : upload.noSpace(problem),
    other: (title) => `Der Server meldet: „${title}“`,
  },
  rescue: {
    line: (title) =>
      `Du kannst die Notiz „${title}“ nicht mehr öffnen. Dein nicht gespeicherter Text ist noch hier.`,
    show: "Meinen Text ansehen",
    title: "Dein nicht gespeicherter Text",
    about: (title) =>
      `Du kannst die Notiz „${title}“ nicht mehr öffnen. Dieser Text ist nur auf diesem Gerät.`,
    maybeLine: (title) =>
      `Stube hat deine neue Notiz „${title}“ nie bestätigt. Dein Text ist noch hier.`,
    maybeAbout: (title) =>
      `Dein Text ist vielleicht schon in „${title}“, aber Stube hat das nie bestätigt. Suche diese Notiz, bevor du den Text noch einmal speicherst.`,
    text: "Dein Text",
    notebook: "Notizbuch für die neue Notiz",
    later: "Später",
    remove: "Von diesem Gerät löschen",
    copy: "Text kopieren",
    save: "Als neue Notiz speichern",
    copied: "Dein Text ist kopiert. Er bleibt auch auf diesem Gerät.",
    notCopied:
      "Der Text konnte nicht kopiert werden. Markiere ihn hier und kopiere ihn selbst.",
    noNotes:
      "Du kannst in diesem Notizbuch keine Notizen hinzufügen. Wähle ein anderes.",
    unsure: `Stube hat das nicht bestätigt. ${HERE} Versuche es noch einmal.`,
    sure: "Diesen Text von diesem Gerät löschen? Stube hat keine andere Kopie davon.",
    maybeSure:
      "Diesen Text von diesem Gerät löschen? Vielleicht hat Stube keine andere Kopie davon.",
    cancel: "Abbrechen",
    delete: "Löschen",
  },
  notDeleted: (title) =>
    `„${title}“ wurde nicht gelöscht. Versuche es noch einmal.`,
  ticks: {
    keepsChanging: (name) => `„${name}“ wird gerade ständig geändert.`,
    unread: (name) =>
      `„${name}“ wurde inzwischen geändert und konnte nicht noch einmal gelesen werden.`,
    notNote: (name) =>
      `„${name}“ wurde inzwischen geändert und lässt sich nicht mehr als Notiz anzeigen.`,
    gone: (name, count) =>
      `„${name}“ wurde inzwischen geändert. Deshalb ${count === 1 ? "wurde 1 Häkchen" : `wurden ${String(count)} Häkchen`} nicht gespeichert. So ist die Notiz jetzt.`,
    back: (why, count) =>
      `${why} ${count === 1 ? "Dein Häkchen wurde" : "Deine Häkchen wurden"} nicht gespeichert.`,
  },
  view: {
    missing: "Noch keine Notiz mit diesem Namen",
    done: "Erledigt",
    notDone: "Nicht erledigt",
  },
  linked: { title: "Verlinkt in", more: "Und in weiteren Notizen." },
  rename: {
    title: "Notiz umbenennen",
    action: "Umbenennen",
    alone: "Nur die Notiz umbenennen",
    tooMany: (count) =>
      `Links hierher stehen in ${notes(count)}. Das sind zu viele, um sie zu ändern. Sie führen dann nicht mehr hierher.`,
    unchecked: `Links zu dieser Notiz ändern sich nicht, ${PART}`,
    will: (count, shared) =>
      `Links hierher in ${notes(count)} bekommen den neuen Namen${shared ? ", auch die von anderen Personen" : ""}.`,
    keeps: (count) => `Links in ${notes(count)} behalten den alten Namen.`,
    done: (name) => `Umbenannt in „${name}“.`,
    doneAlone: (name, count) =>
      `Umbenannt in „${name}“. Links mit dem alten Namen in ${notes(count)} funktionieren nicht mehr.`,
    now: (count) => `Links in ${notes(count)} haben jetzt den neuen Namen.`,
    uncheckedNow: `Links zu dieser Notiz haben sich nicht geändert, ${PART}`,
  },
};
