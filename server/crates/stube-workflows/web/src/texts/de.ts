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
    start: "Regeln lassen sich vorerst über einen Assistenten einrichten.",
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
  },
  confirm: {
    title: "Regel einschalten",
    action: "Regel einschalten",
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
