import type { Texts } from "./index.ts";

/** Workflows in German with "du". */
export const de: Texts = {
  values: {
    decimal: (stored) => stored.replace(".", ","),
  },
  buttons: {
    tryAgain: "Noch einmal versuchen",
    refresh: "Neu laden",
  },
  list: {
    title: "Abläufe",
    loading: "Regeln werden geladen",
    loadFailed: "Die Regeln konnten nicht geladen werden",
    moreFailed: "Weitere Regeln konnten nicht geladen werden",
    empty: "Noch keine Regeln",
    start:
      "Lege eine Regel an, die einen Einkaufsartikel hinzufügt, wenn der Bestand knapp wird.",
    new: "Neue Regel",
    yours: "Deine Regeln",
    more: "Weitere Regeln laden",
    on: "Ein",
    off: "Aus",
    turnOn: "Einschalten",
    turnOff: "Ausschalten",
    turnedOn: "Regel eingeschaltet.",
    turnedOff:
      "Regel ausgeschaltet. Noch wartende Ergänzungen werden abgebrochen.",
    stopped: "Du kannst die Tabelle oder Liste dieser Regel nicht mehr sehen.",
    changed:
      "Die Regel hat sich inzwischen geändert. Ihr neuer Stand wird angezeigt.",
    notConfirmed:
      "Es ist nicht sicher, ob es geklappt hat. Versuche es noch einmal: Es passiert nur einmal.",
    tooOld:
      "Dieser Versuch ist zu lange her, um ihn zu wiederholen. Sieh in der Liste nach, wie es steht.",
    tableAndList: (table, list) => `${table} → ${list}`,
    unknownTable: "eine Tabelle, die du nicht sehen kannst",
    unknownList: "eine Einkaufsliste, die du nicht sehen kannst",
    unnamed: "Regel ohne Namen",
    moreActions: (rule) => `Weitere Aktionen für ${rule}`,
    change: "Ändern",
    delete: "Löschen",
    history: "Verlauf",
    deleted: "Regel gelöscht.",
  },
  history: {
    title: "Verlauf",
    loading: "Verlauf wird geladen",
    loadFailed: "Der Verlauf konnte nicht geladen werden",
    moreFailed: "Weitere Läufe konnten nicht geladen werden",
    empty: "Noch nichts.",
    emptyDescription:
      "Jedes Mal, wenn diese Regel einen Artikel hinzufügt, erscheint es hier.",
    runs: "Läufe",
    more: "Weitere Läufe laden",
    back: "Zurück",
    hint: "Ein Artikel, der schon auf der Liste ist, wird nicht doppelt hinzugefügt.",
    trying: "Neuer Versuch läuft.",
    noLonger: "Dieser Lauf kann nicht mehr wiederholt werden.",
    accessEnded:
      "Der Zugriff auf die Tabelle oder Liste ist beendet, darum kann dieser Lauf nicht wiederholt werden. Schalte die Regel aus und wieder ein, dann klappt es für spätere Ergänzungen.",
    unknown:
      "Es ist nicht sicher, ob es geklappt hat. Versuche es noch einmal: Ein Artikel wird nicht doppelt hinzugefügt.",
    tooOld:
      "Dieser Versuch ist zu lange her, um ihn zu wiederholen. Sieh im Verlauf nach, wie es steht.",
    followFailed: "Der Stand konnte nicht gelesen werden.",
    words: {
      pending: "Wartet.",
      running: "Wird jetzt hinzugefügt.",
      succeeded: "Zur Liste hinzugefügt.",
      ruleChanged:
        "Abgebrochen, weil die Regel geändert oder ausgeschaltet wurde.",
      accessEnded:
        "Gestoppt, weil der Zugriff beendet oder die Regel ausgeschaltet wurde.",
      temporary: "Wegen eines vorübergehenden Problems hat es nicht geklappt.",
      interrupted: "Vor dem Ende unterbrochen.",
      notAccepted: "Die Liste hat den Artikel nicht angenommen.",
      unknown: "Nicht abgeschlossen.",
    },
    maybe: "Der Artikel ist vielleicht schon auf der Liste.",
    nothing: "Es wurde nichts hinzugefügt.",
  },
  editor: {
    title: "Regel einrichten",
    titleEdit: "Regel ändern",
    loading: "Tabellen und Listen werden geladen",
    loadFailed: "Die Tabellen und Listen konnten nicht geladen werden",
    table: "Tabelle",
    needsTables:
      "Abläufe braucht Tabellen. Bitte einen Admin, es einzuschalten, oder prüfe deinen Zugriff.",
    needsTasks:
      "Abläufe braucht Aufgaben. Bitte einen Admin, es einzuschalten, oder prüfe deinen Zugriff.",
    noTables: "Lege in Tabellen eine Tabelle mit zwei Zahlenfeldern an.",
    needsTwoDecimals: "Braucht zwei Zahlenfelder.",
    row: "Zeile",
    search: "Zeilen suchen",
    noRows: "Keine Zeilen zum Auswählen.",
    noRowsMatch: "Keine Zeilen gefunden.",
    moreRows: "Weitere Zeilen laden",
    rowsLoading: "Zeilen werden geladen",
    rowsFailed: "Die Zeilen konnten nicht geladen werden",
    stock: "Bestandsfeld",
    minimum: "Mindestfeld",
    list: "Einkaufsliste",
    noList:
      "In Aufgaben wird eine geteilte Liste gebraucht. Lege dort eine an oder teile eine, und komm dann zurück.",
    item: "Artikel",
    itemDescription: "Der Einkaufsartikel, den diese Regel hinzufügt.",
    itemRequired: "Gib 1 bis 200 Zeichen ein.",
    itemTooLong: "Höchstens 200 Zeichen.",
    review: "Prüfen",
    reviewPending:
      "Wähle eine Tabelle, eine Zeile, zwei Felder und eine Einkaufsliste, um zu sehen, was passiert.",
    confirm: "Regel einschalten",
    saveAndTurnOn: "Speichern und einschalten",
    saveOff: "Speichern und aus lassen",
    cancel: "Abbrechen",
    savedOff: "Die Regel ist gespeichert, aber aus.",
    savedOffEdit: "Regel gespeichert. Sie ist aus.",
    changedElsewhere: "Diese Regel wurde woanders geändert.",
    useMine: "Meine Version verwenden",
    loadNewer: "Neuere Regel laden",
    nowOn:
      "Diese Regel ist jetzt eingeschaltet. Ihr neuer Stand wird angezeigt.",
    savedNotConfirmed:
      "Die Regel ist gespeichert. Das Einschalten konnte nicht bestätigt werden; prüfe, ob sie an ist.",
    notConfirmed:
      "Es ist nicht sicher, ob es geklappt hat. Versuche es noch einmal: Es passiert nur einmal.",
    lostTable: "Du kannst diese Tabelle nicht mehr sehen. Wähle neu.",
    lostRows: "Du kannst diese Zeilen nicht mehr sehen. Wähle neu.",
    lostRow: "Du kannst diese Zeile nicht mehr sehen. Wähle neu.",
    lostList: "Du kannst diese Einkaufsliste nicht mehr sehen. Wähle neu.",
    fieldsChanged:
      "Die Zahlenfelder der Tabelle haben sich geändert. Wähle sie neu.",
  },
  confirm: {
    title: "Regel einschalten",
    action: "Regel einschalten",
    cancel: "Abbrechen",
  },
  change: {
    title: "Regel ändern",
    offFirst:
      "Um diese Regel zu ändern, wird sie zuerst ausgeschaltet. Noch wartende Ergänzungen werden abgebrochen.",
    action: "Ausschalten und ändern",
    cancel: "Abbrechen",
  },
  remove: {
    title: "Regel löschen?",
    warning:
      "Noch wartende Ergänzungen werden abgebrochen. Artikel, die schon auf der Liste sind, bleiben. Das kann nicht rückgängig gemacht werden.",
    history: "Dein Verlauf wird ebenfalls gelöscht.",
    action: "Regel löschen",
    cancel: "Abbrechen",
  },
  review: {
    condition: (stock, row, minimum) =>
      `Wenn ${stock} von ${row} unter ${minimum} fällt`,
    values: (stock, minimum) => `(jetzt ${stock}, Minimum ${minimum})`,
    effect: (item, list) => `${item} wird zu ${list} hinzugefügt.`,
    now: "Jetzt wird nichts hinzugefügt. Das passiert jedes Mal, wenn der Bestand vom Minimum oder mehr darunter fällt.",
    below:
      "Der Bestand ist schon unter dem Minimum. Erhöhe ihn zuerst auf das Minimum oder mehr.",
    missing: "Trage zuerst beide Zahlenwerte in der Zeile ein.",
  },
  audience: {
    household: "Alle in deinem Haushalt außer Gästen können diese Liste sehen.",
    people: "Nur einige Personen im Haushalt können diese Liste sehen.",
    you: "Nur du kannst diese Liste sehen.",
    unknown: "Andere Personen sehen diese Liste vielleicht.",
  },
  row: {
    unnamed: "Zeile ohne Namen",
  },
  problems: {
    validation: "Prüfe die Felder und versuche es noch einmal.",
    forbidden: "Das kannst du nicht mehr.",
    notFound: "Das gibt es nicht mehr.",
    conflict:
      "Die Regel hat sich inzwischen geändert. Prüfe sie und versuche es noch einmal.",
    precondition:
      "Die Regel hat sich inzwischen geändert. Prüfe sie und versuche es noch einmal.",
    unauthenticated: "Deine Anmeldung ist abgelaufen. Melde dich neu an.",
    rateLimited: "Zu viele Anfragen. Versuche es gleich noch einmal.",
    notReady: "Noch nicht bereit. Versuche es gleich noch einmal.",
    failed: "Das hat nicht geklappt.",
  },
};
