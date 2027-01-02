import type { Texts } from "./index.ts";

/** Tables in German with "du". */
export const de: Texts = {
  kinds: {
    text: "Text",
    decimal: "Zahl",
    date: "Datum",
    boolean: "Ja oder Nein",
  },
  values: {
    decimal: (stored) => stored.replace(".", ","),
    date: (stored) => stored.replace(/^(\d{4})-(\d\d)-(\d\d)$/, "$3.$2.$1"),
    typedDecimal: (typed) =>
      // "1.234" is a thousand to one person and a little more than one to another.
      /^-?[1-9]\d{0,2}(\.\d{3})+(,\d*)?$/.test(typed)
        ? { problem: "Bitte ohne Tausenderpunkt, zum Beispiel 1234,50." }
        : { value: typed.replace(/^(-?\d+),(\d+)$/, "$1.$2") },
  },
  yes: "Ja",
  no: "Nein",
  blankRow: "ohne Inhalt",
  roles: { owner: "Eigene Tabelle", editor: "Ändern", reader: "Ansehen" },

  buttons: {
    more: "Weitere Aktionen",
    cancel: "Abbrechen",
    close: "Schließen",
    save: "Speichern",
    reload: "Neu laden",
    tryAgain: "Noch einmal versuchen",
    refresh: "Neu laden",
    share: "Teilen",
  },
  tableName: "Name der Tabelle",
  enterTableName: "Gib der Tabelle einen Namen.",
  noAnswer:
    "Das konnte nicht gespeichert werden. Prüfe die Verbindung und versuche es noch einmal.",
  notConfirmed:
    "Es ist nicht sicher, ob gespeichert wurde. Versuche es noch einmal: Die Änderung wird nur einmal gemacht.",

  list: {
    title: "Tabellen",
    yours: "Deine Tabellen",
    create: "Neue Tabelle",
    loading: "Tabellen werden geladen",
    loadingOne: "Tabelle wird geladen",
    loadFailed: "Die Tabellen konnten nicht geladen werden",
    loadOneFailed: "Die Tabelle konnte nicht geladen werden",
    openAppFailed: "Die App konnte nicht geöffnet werden",
    notFound: "Das wurde nicht gefunden",
    empty: "Noch keine Tabellen",
    start:
      "Lege eine private Tabelle an, zum Beispiel für alles, was ihr im Haushalt habt.",
  },
  create: {
    title: "Neue Tabelle",
    about: "Eine Tabelle siehst nur du, bis du sie teilst.",
    action: "Tabelle anlegen",
    failed: "Die Tabelle konnte nicht angelegt werden",
    tooOld:
      "Dieser Versuch ist zu lange her, um ihn zu wiederholen, und hat vielleicht geklappt. Sieh erst bei den Tabellen nach, bevor du sie noch einmal anlegst.",
    notConfirmed:
      "Es ist nicht sicher, ob die Tabelle angelegt wurde. Versuche es noch einmal: Sie wird nur einmal angelegt.",
  },

  table: {
    all: "Alle Tabellen",
    export: "Exportieren",
    columns: "Spalten",
    rename: "Tabelle umbenennen",
    newRow: "Neue Zeile",
    addColumn: "Spalte hinzufügen",
    columnsFirst: "Zuerst braucht die Tabelle Spalten, danach kommen Zeilen.",
    columnList: "Spalten der Tabelle",
    renameColumn: "Umbenennen",
    renameThis: (column) => `${column} umbenennen`,
    loadFailed: "Die Zeilen konnten nicht geladen werden",
    moreFailed: "Weitere Zeilen konnten nicht geladen werden",
    restFailed: "Die übrigen Zeilen konnten nicht geladen werden.",
    openFailed: "Die Zeile konnte nicht geöffnet werden",
    row: "Zeile",
    open: "Öffnen",
    openThis: (row) => `Zeile ${row} öffnen`,
    empty: "Noch keine Zeilen",
    start: "Füge die erste Zeile hinzu.",
    noRows: "Diese Tabelle hat keine Zeilen.",
    noMatch: "Keine passenden Zeilen",
  },
  filter: {
    label: "Filtern und sortieren",
    column: "Spalte filtern",
    chooseColumn: "Spalte wählen",
    value: "Gesuchter Wert",
    true: "ja",
    false: "nein",
    boolean: "ja oder nein",
    enterBoolean: "Gib „ja“ oder „nein“ ein.",
    clear: "Filter entfernen",
    applied: (column, value) => `${column}: ${value}`,
    sorted: (column, descending) =>
      `Sortiert nach ${column}, ${descending ? "absteigend" : "aufsteigend"}`,
    clearSort: "Sortierung entfernen",
    sort: "Sortieren nach",
    defaultOrder: "Standard",
    direction: "Reihenfolge",
    ascending: "Aufsteigend",
    descending: "Absteigend",
  },

  row: {
    create: "Neue Zeile",
    title: "Zeile",
    cannotAdd: "Du kannst in dieser Tabelle keine Zeilen mehr hinzufügen.",
    cannotChange: "Du kannst diese Zeile ansehen, aber nicht ändern.",
    fillIn: "Trage ein, was in der neuen Zeile stehen soll.",
    edit: "Ändere die Werte und speichere sie dann.",
    add: "Zeile hinzufügen",
    nowChecked: (yes) =>
      `Jetzt „${yes ? "Ja" : "Nein"}“ in der gespeicherten Zeile.`,
    nowValue: (value) =>
      value === ""
        ? "Jetzt leer in der gespeicherten Zeile."
        : `Jetzt „${value}“ in der gespeicherten Zeile.`,
    tooOld:
      "Dieser Versuch ist zu lange her, um ihn zu wiederholen, und hat vielleicht geklappt. Sieh erst bei den Zeilen nach, bevor du noch einmal speicherst.",
    conflict:
      "Jemand hat diese Zeile inzwischen geändert. Lade den neuen Stand und sieh ihn dir an. Deine Änderungen bleiben hier stehen.",
    reloadFailed: "Die Zeile konnte nicht neu geladen werden",
    remove: "Zeile löschen",
    removeAsk:
      "Soll diese Zeile gelöscht werden? Das lässt sich nicht rückgängig machen.",
    keep: "Zeile behalten",
    removeAction: "Löschen",
    removeNoAnswer:
      "Die Zeile konnte nicht gelöscht werden. Prüfe die Verbindung und versuche es noch einmal.",
    removeNotConfirmed:
      "Es ist nicht sicher, ob die Zeile gelöscht wurde. Versuche es noch einmal: Sie wird nur einmal gelöscht.",
    removeConflict:
      "Jemand hat diese Zeile inzwischen geändert. Lade erst den neuen Stand, bevor du sie löschst.",
  },

  schema: {
    renameTable: "Tabelle umbenennen",
    aboutTable: "Nur der Name ändert sich. Die Zeilen bleiben, wie sie sind.",
    addColumn: "Spalte hinzufügen",
    aboutNew:
      "In den vorhandenen Zeilen bleibt die neue Spalte leer. Ihre Art lässt sich später nicht ändern.",
    renameColumn: "Spalte umbenennen",
    aboutColumn: "Was schon in der Spalte steht, bleibt erhalten.",
    columnName: "Name der Spalte",
    enterColumnName: "Gib der Spalte einen Namen.",
    type: "Art",
    add: "Hinzufügen",
    now: (name) => `Jetzt „${name}“ in der gespeicherten Tabelle.`,
    tooOld:
      "Dieser Versuch ist zu lange her, um ihn zu wiederholen, und hat vielleicht geklappt. Lade die Tabelle neu, bevor du noch einmal speicherst.",
    conflict:
      "Jemand hat diese Tabelle inzwischen geändert. Lade den neuen Stand und sieh ihn dir an. Deine Änderung bleibt hier stehen.",
    reloadFailed: "Die Tabelle konnte nicht neu geladen werden",
  },

  share: {
    title: (table) => `„${table}“ teilen`,
    about:
      "Andere sehen diese Tabelle, sobald du sie mit ihnen teilst. „Ändern“ heißt, auch ihre Zeilen zu ändern.",
    loading: "Wird geladen",
    loadFailed: "Das Teilen konnte nicht geladen werden",
    people: "Wer die Tabelle sieht",
    accessOf: (person) => `Zugriff für ${person}`,
    remove: (person) => `Zugriff für ${person} beenden`,
    onlyYou: "Diese Tabelle siehst nur du.",
    loadingMembers: "Mitglieder des Haushalts werden geladen …",
    membersFailed: "Die Mitglieder des Haushalts konnten nicht geladen werden",
    reloadMembers: "Mitglieder neu laden",
    person: "Person",
    choosePerson: "Person wählen",
    access: "Zugriff",
    noOneElse: "Außer dir ist niemand im Haushalt.",
    everyone: "Alle im Haushalt haben schon Zugriff.",
    done: "Fertig",
    refreshFailed: "Das Teilen konnte nicht aktualisiert werden",
    notRefreshed:
      "Es konnte nicht nachgesehen werden, wer die Tabelle jetzt sieht.",
    notRefreshedWhy: (why) =>
      `Es konnte nicht nachgesehen werden, wer die Tabelle jetzt sieht. ${why}`,
    tooOld:
      "Dieser Versuch ist zu lange her, um ihn zu wiederholen. Prüfe, wer Zugriff hat, und versuche es noch einmal.",
    noAnswer:
      "Der Zugriff konnte nicht geändert werden. Prüfe die Verbindung und versuche es noch einmal.",
    conflict:
      "Jemand hat diese Tabelle inzwischen geändert. Jetzt ist der neue Stand zu sehen. Versuche es noch einmal.",
    notConfirmed:
      "Es ist nicht sicher, ob der Zugriff geändert wurde. Versuche es noch einmal: Er wird nur einmal geändert.",
  },

  app: {
    publish: "Als App anbieten",
    about:
      "Alle, die diese Tabelle schon sehen, finden die App in ihrem Startmenü. Wird die App später entfernt, bleibt die Tabelle geteilt, wie sie ist.",
    name: "Name der App",
    enterName: "Gib der App einen Namen.",
    icon: "Symbol",
    icons: {
      grid: "Raster",
      folder: "Ordner",
      list: "Liste",
      archive: "Archiv",
      document: "Dokument",
      check: "Haken",
    },
    action: "Anbieten",
    tooOld:
      "Dieser Versuch ist zu lange her, um ihn zu wiederholen. Sieh erst bei den Apps nach, bevor du es noch einmal versuchst.",
    notConfirmed:
      "Es ist nicht sicher, ob die App jetzt angeboten wird. Versuche es noch einmal: Sie wird nur einmal angelegt.",
    checking: "Es wird nachgesehen, ob es eine App gibt",
    checkAgain: "Noch einmal nach der App sehen",
    remove: "App entfernen",
    removeAsk: (app) => `App „${app}“ entfernen?`,
    aboutRemove:
      "Die App verschwindet aus allen Startmenüs, und ihr Link führt nirgendwo mehr hin. Die Tabelle bleibt geteilt, wie sie ist.",
    removeTooOld:
      "Dieser Versuch ist zu lange her, um ihn zu wiederholen. Sieh erst bei den Apps nach, bevor du es noch einmal versuchst.",
    removeNotConfirmed:
      "Es ist nicht sicher, ob die App entfernt wurde. Versuche es noch einmal: Sie wird nur einmal entfernt.",
  },

  export: {
    title: (table) => `„${table}“ exportieren`,
    about:
      "Die ganze Tabelle wird als ZIP-Datei gespeichert, auch die Zeilen, die der Filter gerade ausblendet. Die Datei bleibt auf diesem Gerät, auch wenn der Zugriff später endet.",
    action: "ZIP speichern",
    failed: "Die Tabelle konnte nicht exportiert werden",
    noArchive:
      "Der Server hat keine ZIP-Datei geschickt. Es wurde nichts gespeichert.",
    empty: "Die Datei war leer. Es wurde nichts gespeichert.",
    file: "Tabelle",
  },
};
