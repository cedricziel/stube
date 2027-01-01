import { gains, loses } from "../share-questions-de.ts";
import type { UiTexts } from "./index.ts";

/** The household as one, inside a sentence. */
const inside = (who: string) =>
  who.replace(/^Alle im Haushalt$/, "alle im Haushalt");

/** The same texts in German. None of them says "du" or "Sie", so they fit both. */
export const de: UiTexts = {
  loading: "Wird geladen",
  choose: "Auswählen …",
  breadcrumb: "Pfad",
  problem: {
    signin: "Anmelden",
    retry: "Noch einmal versuchen",
    reload: "Neu laden",
  },
  restore: {
    action: "Wiederherstellen",
    item: (name) => `${name} wiederherstellen`,
    close: "Schließen",
    cancel: "Abbrechen",
    more: "Mehr anzeigen",
  },
  share: {
    title: (name) => `„${name}“ teilen`,
    about: (_, many) =>
      `„Ansehen“ heißt, die ${many} zu sehen. „Ändern“ heißt auch, sie hinzuzufügen, zu ändern und zu löschen. Teilen, umbenennen und löschen kann nur, wer es angelegt hat.`,
    see: "Ansehen",
    change: "Ändern",
    done: "Fertig",
    choose: "Person wählen",
    label: "Teilen",
    loading: "Wird geladen: wer Zugriff hat",
    missing:
      "Das Teilen konnte nicht geladen werden. Bitte die Seite neu laden.",
    unread: "Es konnte nicht geladen werden, wer Zugriff hat.",
    forbidden:
      "Wer Zugriff hat, sehen nur Personen, die das hier teilen können.",
    cancel: "Abbrechen",
    canView: "Ansehen",
    canEdit: "Bearbeiten",
    everyone: "Alle im Haushalt",
    everyoneNote:
      "„Alle im Haushalt“ gilt auch für Personen, die später dazukommen. Gäste können es nicht sehen.",
    allOf: (household) => `${household ?? "Haushalt"}, alle`,
    membersOf: (household) => `${household ?? "Haushalt"}, Mitglieder`,
    someone: "Jemand",
    guest: "Gast, sieht das jetzt nicht",
    through: (role) => `Über „Alle im Haushalt“: ${role}`,
    onlyYou: "Noch nicht geteilt",
    nobody: "Mit niemandem im Haushalt geteilt",
    with: "Teilen mit",
    person: "Person",
    access: "Zugriff",
    accessOf: (who) => `Zugriff für ${inside(who)}`,
    removeOf: (who) => `Zugriff für ${inside(who)} beenden`,
    share: "Teilen",
    stop: "Nicht mehr teilen",
    give: "Zugriff geben",
    membersUnread: "Die Mitglieder des Haushalts konnten nicht geladen werden.",
    failed: (action, reason) =>
      reason === undefined
        ? `${action}.`
        : `${action}. Der Server meldet: „${reason}“`,
    notShared: "Das konnte nicht geteilt werden",
    notChanged: "Der Zugriff konnte nicht geändert werden",
    notRemoved: "Der Zugriff konnte nicht beendet werden",
    removedMeanwhile: (who) =>
      `Der Zugriff für ${inside(who)} wurde inzwischen beendet und deshalb nicht geändert.`,
    changedMeanwhile: (who) =>
      `Der Zugriff für ${inside(who)} wurde inzwischen geändert. Bitte prüfen und noch einmal wählen.`,
    gains,
    loses,
  },
  links: {
    view: "Link zum Ansehen",
    upload: "Link zum Hochladen",
    until: (day, password) =>
      `${day === undefined ? "Läuft nicht ab" : `Gültig bis ${day}`}${password ? " · Passwort" : ""}`,
    justMade: "Gerade erstellt",
    revoke: "Link beenden",
    end: "Link beenden",
    existing:
      "Hier gibt es schon einen eigenen Link. Seine Adresse kann nicht noch einmal angezeigt werden. Er lässt sich beenden, oder ein neuer kommt dazu.",
    link: "Link",
    new: "Neuer Link",
    create: "Link erstellen",
    notCreated: "Der Link konnte nicht erstellt werden",
    copy: "Link kopieren",
    copied: "Link kopiert",
    notCopied:
      "Der Link konnte nicht kopiert werden. Er lässt sich markieren und von Hand kopieren.",
    once: "Am besten gleich kopieren: Der Link ist nur jetzt zu sehen.",
    password: "Passwort (optional)",
    passwordRule: "Mindestens 12 Zeichen",
    lasts: "Gültigkeit",
    days: (count) => (count === 1 ? "1 Tag" : `${String(count)} Tage`),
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
    percent: (percent) => `${String(percent)} %`,
    clear: "Liste leeren",
    pause: "Uploads anhalten",
    resume: "Uploads fortsetzen",
    retry: "Noch einmal versuchen",
    retryRow: (file) => `${file} noch einmal versuchen`,
    cancelRow: (file) => `${file} abbrechen`,
    cancelled: "Abgebrochen",
    progress: (file) => `${file} hochgeladen`,
  },
};
