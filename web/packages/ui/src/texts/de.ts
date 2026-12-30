import type { UiTexts } from "./index.ts";

/** The same texts in German. None of them says "du" or "Sie", so they fit both. */
export const de: UiTexts = {
  loading: "Wird geladen",
  choose: "Auswählen …",
  breadcrumb: "Pfad",
  problem: {
    signin: "Anmelden",
    retry: "Erneut versuchen",
    reload: "Neu laden",
  },
  restore: {
    action: "Wiederherstellen",
    item: (name) => `${name} wiederherstellen`,
    close: "Schließen",
  },
  share: {
    title: (name) => `„${name}“ teilen`,
    about: (kind, many) =>
      `„Ansehen“ heißt, die ${many} zu sehen. „Ändern“ heißt auch, sie hinzuzufügen, zu ändern und zu löschen. Nur wer etwas angelegt hat (${kind}), kann es teilen, umbenennen oder löschen.`,
    see: "Ansehen",
    change: "Ändern",
    done: "Fertig",
    choose: "Person wählen",
  },
  form: {
    save: "Speichern",
    wholeNumber: "Hier gehört eine ganze Zahl hin.",
    number: "Hier gehört eine Zahl hin.",
    atLeast: (least) => `Der kleinste Wert ist ${String(least)}.`,
    atMost: (most) => `Der größte Wert ist ${String(most)}.`,
    apiOnly: "Diese Einstellung lässt sich nur über die API ändern.",
  },
  stat: {
    loading: (label) => `${label} wird geladen`,
    same: "Unverändert",
    more: (by) => `Zunahme ${by}`,
    less: (by) => `Abnahme ${by}`,
  },
  table: {
    actions: "Aktionen",
    selected: (count) => `${String(count)} ausgewählt`,
    export: "Aktuelle Filter als CSV exportieren",
    clearFilters: "Alle Filter entfernen",
    select: "Auswahl",
    selectRow: "Zeile auswählen",
    filter: (column) => `${column} filtern`,
    loading: "Wird geladen …",
    none: "Keine Ergebnisse",
    loadingMore: "Mehr wird geladen …",
    loadingResults: "Weitere Ergebnisse werden geladen",
  },
  list: {
    selected: (count) => `${String(count)} ausgewählt`,
    loadingMore: "Mehr wird geladen",
    moreFailed: "Der Rest der Liste konnte nicht geladen werden.",
  },
  uploads: {
    title: "Uploads",
    all: "Alle Uploads",
    sending: (count) =>
      count === 1
        ? "1 Datei wird hochgeladen"
        : `${String(count)} Dateien werden hochgeladen`,
    failed: (count) =>
      count === 1
        ? "Upload fehlgeschlagen"
        : `${String(count)} Uploads fehlgeschlagen`,
    failedCount: (count) => `${String(count)} fehlgeschlagen`,
    done: (done, all) => `${String(done)} von ${String(all)} hochgeladen`,
    preparing: "Upload wird vorbereitet",
    preparingRow: (percent) => `Wird vorbereitet … ${String(percent)} %`,
    clear: "Liste leeren",
    pause: "Uploads anhalten",
    resume: "Uploads fortsetzen",
    retry: "Erneut versuchen",
    retryRow: (file) => `${file} erneut versuchen`,
    cancelRow: (file) => `${file} abbrechen`,
    cancelled: "Abgebrochen",
    progress: (file) => `${file} hochgeladen`,
  },
};
