import { ProblemError } from "@stube/sdk";
import { inPageLanguage } from "@stube/ui";
import { clientProblem } from "../api.ts";
import type { NotesTexts } from "./notes-en.ts";

/** Also after "in". */
const notes = (count: number): string =>
  count === 1 ? "1 Notiz" : `${String(count)} Notizen`;
const links = (count: number): string => `Links in ${notes(count)}`;

/** The window of Notes in German with "du"; `notes-de-formal.ts` has what differs with "Sie". */
export const window: NotesTexts = {
  title: "Notizen",
  problem: (error) =>
    error instanceof ProblemError
      ? inPageLanguage(error)
      : clientProblem(
          "Die Notizen konnten nicht geladen werden",
          "Prüfe die Verbindung und versuche es noch einmal.",
        ),
  opening: "Notizen werden geöffnet",
  openingBook: "Notizbuch wird geöffnet",
  cancel: "Abbrechen",
  close: "Schließen",
  tryAgain: "Noch einmal versuchen",
  undo: "Rückgängig",
  who: {
    alone: "Nur du kannst dieses Notizbuch sehen",
    others: "Auch andere können dieses Notizbuch sehen",
    shared: "Mit dir geteilt",
  },
  bar: {
    label: "Notizbuch",
    open: "Notiz öffnen",
    openTip: "Notiz nach Name oder Text öffnen (Strg oder Cmd + O)",
    today: "Heute",
    todayTip: "Die Notiz für heute",
    notesIn: (book) => `Notizen in „${book}“`,
  },
  astray:
    "Ein Text ist nicht gespeichert, und sein Notizbuch gibt es nicht mehr.",
  showText: "Text anzeigen",
  closed: "Du kannst dieses Notizbuch nicht öffnen",
  openBook: (name) => `„${name}“ öffnen`,
  none: "Hier sind noch keine Notizen. Markdown-Dateien, die du in der App „Dateien“ in diesen Ordner legst, erscheinen auch hier.",
  gone: "Diese Notiz ist nicht hier",
  goneAbout: "Vielleicht wurde sie verschoben, umbenannt oder gelöscht.",
  first: "Schreibe deine erste Notiz",
  choose: "Wähle eine Notiz",
  start: "Losschreiben",
  noToday: "Für heute gibt es noch keine Notiz.",
  hidden:
    "Namen, die mit einem Punkt beginnen, bleiben ausgeblendet. Ändere den Link, um diese Notiz anzulegen.",
  unsaved:
    "Eine Notiz konnte nicht gespeichert werden. Schließe das Fenster noch einmal, um es ohne sie zu verlassen.",
  noSearch: "Die Suche konnte nicht geladen werden. Versuche es noch einmal.",
  deleted: {
    failed: (title, why) => `„${title}“ wurde nicht gelöscht. ${why}`,
    before: (title) => `„${title}“ ist nicht mehr hier.`,
    done: (title) => `„${title}“ ist im Papierkorb.`,
    elsewhere: (title) =>
      `„${title}“ ist wieder da, aber den Ordner gibt es nicht mehr. Suche die Notiz in Dateien.`,
    renamed: (title, now) =>
      `„${title}“ ist wieder da und heißt jetzt „${now}“, weil eine andere Notiz inzwischen den alten Namen hat.`,
    notThere: (title) => `„${title}“ ist nicht mehr im Papierkorb.`,
    still: (title, why) => `„${title}“ ist noch im Papierkorb. ${why}`,
  },
  move: {
    title: "Notiz verschieben",
    folder: "Ordner",
    choose: "Ordner auswählen",
    noFolder:
      "Dieses Notizbuch hat keinen anderen Ordner. In Dateien kannst du einen anlegen.",
    tooMany: (count) =>
      `${links(count)} müssten geändert werden, zu viele auf einmal. Vielleicht funktionieren sie danach nicht mehr.`,
    unchecked:
      "Links werden nicht geändert, weil du nicht das ganze Notizbuch öffnen kannst.",
    will: (count, shared) =>
      `${links(count)} werden geändert${shared ? ", auch in Notizen von anderen" : ""}, damit sie weiter funktionieren.`,
    broken:
      "Links in diesen Notizen funktionieren danach vielleicht nicht mehr:",
    more: (count) => `und ${String(count)} weitere`,
    only: "Nur die Notiz verschieben",
    move: "Verschieben",
    done: (title, folder, changed, broken) =>
      [
        `„${title}“ ist jetzt in „${folder}“.`,
        ...(changed ? [`${links(changed)} wurden geändert.`] : []),
        ...(broken ? [`${links(broken)} funktionieren vielleicht nicht.`] : []),
      ].join(" "),
    unsaved: (title, folder) =>
      `„${title}“ ist noch in „${folder}“, weil ein Text noch nicht gespeichert ist.`,
    back: (title, broken) =>
      `„${title}“ ist wieder da. ${links(broken)} funktionieren vielleicht nicht.`,
    still: (title, folder, why) => `„${title}“ ist noch in „${folder}“. ${why}`,
  },
  tags: {
    title: "Tags",
    all: "Alle Notizen anzeigen",
    with: (tag) => `Notizen mit #${tag}`,
    none: "Keine Notiz hier hat diesen Tag.",
    one: (tag, count) => `#${tag}, ${notes(count)}`,
  },
  find: {
    placeholder: "Name oder Wörter im Text",
    label: "Name der Notiz oder Wörter in ihrem Text",
    inText: "Im Text",
    noNotes: "Noch keine Notizen.",
    failed: "Der Text der Notizen konnte nicht durchsucht werden.",
    best: "Nur die besten Treffer werden angezeigt. Mit einem weiteren Wort findest du andere.",
    maybe:
      "Vielleicht gibt es mehr Notizen mit diesen Wörtern. Mit einem weiteren Wort findest du sie.",
    nothing: (words) => `Keine Notiz hat „${words}“ im Namen oder im Text.`,
    searching: "Text wird durchsucht …",
  },
  books: {
    label: "Notizbücher",
    home: "Eigene Dateien",
    new: "Neues Notizbuch",
    newMenu: "Neues Notizbuch …",
    create: "Erstellen",
    folder: "Ordner als Notizbuch verwenden",
    folderMenu: "Ordner als Notizbuch verwenden …",
    folderAbout:
      "Die Markdown-Dateien des Ordners erscheinen in Notizen. Im Ordner ändert sich nichts.",
    use: "Diesen Ordner verwenden",
    notOpened: "Dieser Ordner konnte nicht geöffnet werden.",
    openOne: "Öffne den Ordner, den du verwenden möchtest.",
    readOnly: (name) =>
      `Du kannst ${name === undefined ? "diesen Ordner" : `„${name}“`} nicht ändern.`,
    shareMenu: "Dieses Notizbuch teilen …",
    share: (name) =>
      name === undefined ? "Notizbuch teilen" : `„${name}“ teilen`,
    removeMenu: "Dieses Notizbuch entfernen …",
    remove: "Notizbuch entfernen",
    removeAsk: (name) => `Notizbuch „${name}“ entfernen?`,
    removeAbout: (shared) =>
      `Der Ordner und alle seine Notizen bleiben in Dateien.${shared ? " Das Notizbuch wird für alle entfernt, die es sehen können." : ""} Du kannst den Ordner jederzeit wieder als Notizbuch verwenden.`,
  },
};
