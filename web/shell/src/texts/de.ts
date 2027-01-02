import type { SnapZone } from "../wm/index.ts";
import type { Texts } from "./index.ts";
import { upToNine } from "./up-to-nine.ts";

/** The desktop's texts in German with "du"; `de-formal.ts` has those that differ with "Sie". */
export const de: Texts = {
  common: {
    cancel: "Abbrechen",
    close: "Schließen",
    closeWindow: "Fenster schließen",
    tryAgain: "Noch einmal versuchen",
    launcher: "Startmenü",
    home: "Start",
    search: "Suchen",
    apps: "Apps",
    ownFiles: "Eigene Dateien",
    filesOf: (owner) => (owner ? `Dateien von ${owner}` : "Geteilte Dateien"),
  },
  systemApps: {
    search: "Suche",
    settings: "Einstellungen",
    admin: "Verwaltung",
  },
  home: {
    photos: {
      from: (from: string) => `Neue Fotos von ${from}`,
      title: "Neue Fotos",
      line: (count: number, album: string) =>
        `${String(count)} neu in ${album}`,
      open: "Album öffnen",
    },
    today: {
      title: "Heute",
      line: (events, tasks, overdue) =>
        `Heute: ${[
          ...(events
            ? [`${upToNine(events)} ${events === 1 ? "Termin" : "Termine"}`]
            : []),
          ...(tasks
            ? [
                `${upToNine(tasks)} ${tasks === 1 ? "Aufgabe" : "Aufgaben"} ${overdue ? "überfällig" : "fällig"}`,
              ]
            : []),
        ].join(", ")}`,
      more: (count, app) => `Noch ${String(count)} in ${app}`,
      allDay: "Ganztägig",
      until: (time) => `Bis ${time}`,
      birthday: "Geburtstag",
      untitled: "Termin ohne Titel",
      overdue: "Überfällig",
      due: "Heute fällig",
      nobody: "niemand eingetragen",
    },
    recent: "Mach weiter, wo du warst",
    changed: (age: string) => `Geändert ${age}`,
    age: {
      now: "gerade eben",
      minutes: (n: number) => `vor ${String(n)} Min.`,
      hours: (n: number) => `vor ${String(n)} Std.`,
      days: (n: number) => `vor ${String(n)} ${n === 1 ? "Tag" : "Tagen"}`,
    },
    morning: {
      named: (name: string) => `Guten Morgen, ${name}`,
      plain: "Guten Morgen",
    },
    afternoon: {
      named: (name: string) => `Guten Tag, ${name}`,
      plain: "Guten Tag",
    },
    evening: {
      named: (name: string) => `Guten Abend, ${name}`,
      plain: "Guten Abend",
    },
  },
  desktop: {
    label: (household) => `Schreibtisch von ${household}`,
    unnamed: "Schreibtisch",
    app: "App",
    noApps: "Noch keine Apps",
    noAppsAdmin:
      "In diesem Haushalt gibt es noch keine Apps. Schalte in der Verwaltung welche ein und lade Stube dann neu.",
    openAdmin: "Verwaltung öffnen",
    noAppsMember:
      "In diesem Haushalt gibt es noch keine Apps. Bitte einen Admin des Haushalts, welche einzuschalten.",
    updated: "Stube wurde aktualisiert.",
    reload: "Neu laden",
  },
  said: {
    opened: (window) => `Fenster ${window} geöffnet`,
    closed: (window) => `Fenster ${window} geschlossen`,
    focused: (window) => `Fenster ${window} ausgewählt`,
    minimised: (window) => `${window} minimiert`,
    restored: (window) => `${window} wiederhergestellt`,
    snapped: (window, zone) => `${window} ${ZONES[zone]}`,
  },
  window: {
    menu: "Fenstermenü",
    minimise: "Minimieren",
    maximise: "Maximieren",
    restore: "Wiederherstellen",
    move: "Verschieben",
    resize: "Größe ändern",
    snapLeft: "Links anordnen",
    snapRight: "Rechts anordnen",
    moveHint:
      "Mit den Pfeiltasten verschieben, mit Umschalt um 1 px. Enter beendet, Escape bricht ab.",
    resizeHint:
      "Mit den Pfeiltasten die Größe ändern, mit Umschalt um 1 px. Enter beendet, Escape bricht ab.",
    limit: (most) =>
      `Mehr als ${String(most)} Fenster gehen nicht. Schließe eines, um ein neues zu öffnen.`,
  },
  opening: {
    turnedOff: "Diese App wurde ausgeschaltet",
    turnedOffAdvice:
      "Sie ist in diesem Haushalt nicht mehr eingeschaltet. Das Fenster schließt sich, sobald du es benutzt.",
    stopped: "Diese App funktioniert gerade nicht",
    unfit: "Diese App passt nicht zu dieser Version von Stube",
    openAnyway: "Trotzdem öffnen",
    finishFirst:
      "Schließe deine Eingabe in diesem Fenster ab und versuche es dann erneut.",
    notHere: "Diese App gibt es in diesem Haushalt nicht.",
    notInBrowser: (app) => `${app} lässt sich nicht im Browser öffnen.`,
    noItem: "Das wurde nicht gefunden.",
    noAppForItem: "Die passende App dafür ist nicht verfügbar.",
  },
  dock: {
    label: "Dock",
    openApps: "Geöffnete Apps",
    windows: (count) =>
      count === 1 ? "1 Fenster" : `${String(count)} Fenster`,
    badge: (count) => (count === 1 ? "1 Hinweis" : `${String(count)} Hinweise`),
    windowsOf: (app) => `Fenster von ${app}`,
    searchWith: (keys) => `Suchen, ${keys}`,
    tasks: "Laufende Aufgaben",
    tasksShort: "Aufgaben",
    tasksRunning: (count) =>
      `Aufgaben, ${String(count)} ${count === 1 ? "läuft" : "laufen"}`,
  },
  player: {
    label: "Läuft gerade",
    show: (song, app) => `${song}: in ${app} zeigen`,
    play: "Wiedergeben",
    pause: "Anhalten",
    next: "Nächster Titel",
  },
  account: {
    short: "Konto",
    menu: (person) => `Konto: ${person}`,
    current: (household) => `${household} (aktuell)`,
    switchTo: (household) => `Zu ${household} wechseln`,
    switchFailed: (household) => `Der Wechsel zu ${household} ging nicht`,
    signOut: "Abmelden",
    signOutFailed: "Das Abmelden ging nicht",
    question: (action) => `${action}?`,
    otherTabs:
      "Andere Tabs mit Stube in diesem Browser starten neu. Sichere dort vorher, was noch nicht gespeichert ist.",
    unsaved: (count) =>
      `Text in ${count === 1 ? "1 Notiz" : `${String(count)} Notizen`} ist nur auf diesem Gerät. Beim Abmelden wird er gelöscht.`,
    unsavedElsewhere: (count) =>
      `${count === 1 ? "1 Notiz ist" : `${String(count)} Notizen sind`} in einem anderen Haushalt. Wechsle zuerst dorthin, um den Text zu speichern.`,
    saveFirst: "Erst speichern",
    signOutAndDelete: "Abmelden und löschen",
    notDeleted:
      "Du bist abgemeldet, aber der ungespeicherte Text ließ sich nicht löschen. Lösche in diesem Browser die Daten für diese Adresse.",
  },
  launcher: {
    field: "Apps und Inhalte des Haushalts durchsuchen",
    clear: "Suche leeren",
    showFrom: "Ergebnisse anzeigen aus",
    list: "Apps und Ergebnisse",
    all: "Alle",
    albums: "Alben",
    album: "Album",
    note: "Notiz",
    firstLists: { Shopping: "Einkaufen", Chores: "Hausarbeit" },
    untitled: "Ohne Titel",
    places: { private: "Privat", household: "Haushalt" },
    items: (count) => `${String(count)} ${count === 1 ? "Objekt" : "Objekte"}`,
    sharedBy: (person) => `Geteilt von ${person}`,
    showAll: (app) => `Alle in ${app} anzeigen`,
    showEvery: (count) =>
      count === null ? "Alle anzeigen" : `Alle ${String(count)} anzeigen`,
    more: "Mehr Ergebnisse",
    moreAgain: "Weitere Ergebnisse noch einmal laden",
    searching: "Suche läuft",
    loadingMore: "Weitere Ergebnisse werden geladen …",
    moreFailed: "Weitere Ergebnisse konnten nicht geladen werden.",
    unavailable: "Die Suche ist gerade nicht verfügbar.",
    noMatch: (words) => `Keine Apps oder Ergebnisse für „${words}“.`,
    end: "Das sind alle Ergebnisse.",
    photosReading:
      "Deine Fotos werden noch gelesen. Einige können hier fehlen.",
    toMove: "bewegen",
    toOpen: "öffnen",
    toClose: "schließen",
  },
  notifications: {
    title: "Mitteilungen",
    unread: (count) => `Mitteilungen, ${count} ungelesen`,
    failed: "Die Mitteilungen konnten nicht geladen werden.",
    refused: "Das ging nicht. Versuch es noch einmal.",
    unopened: "Das ließ sich nicht öffnen. Versuch es noch einmal.",
    markAllRead: "Alle als gelesen markieren",
    unreadMark: "Ungelesen:",
    left: "Von einem früheren Mitglied",
    dismiss: (notice) => `Entfernen: ${notice}`,
    dismissed: "Entfernt",
    olderFailed: "Ältere Mitteilungen konnten nicht geladen werden.",
    more: "Mehr anzeigen",
    none: "Nichts Neues.",
    loading: "Mitteilungen werden geladen",
    choose: "Worüber möchtest du informiert werden?",
    saved: "Gespeichert",
    notSaved: "Nicht gespeichert",
    settingsFailed:
      "Die Einstellungen für Mitteilungen konnten nicht geladen werden.",
  },
  toasts: { label: "Hinweise", dismiss: "Schließen" },
  reauth: {
    waiting: "Anmeldung abschließen",
    waitingAdvice:
      "Stube wartet auf das Anmeldefenster. Wenn du es geschlossen hast, brich ab und versuch es noch einmal.",
    admin: "Als Admin anmelden",
    adminAdvice:
      "Für die Verwaltung ist eine neue Anmeldung mit einem Admin-Konto nötig.",
    signIn: "Anmelden",
    thisApp: "diese App",
    allow: (app) => `Zugriff auf ${app} erlauben`,
    allowAdvice: (app) => `Deine Anmeldung umfasst ${app} noch nicht.`,
    allowAction: "Zugriff erlauben",
    confirm: "Bist du es?",
    confirmAdvice: "Für diese Änderung ist eine neue Anmeldung nötig.",
    continue: "Weiter",
  },
  shortcuts: {
    title: "Tastenkürzel",
    keys: "Tasten",
    action: "Aktion",
    or: "oder",
    note: (launcher) =>
      `Während du in ein Textfeld schreibst, wirken nur ${launcher}, F6 und Escape.`,
    launcher: "Startmenü öffnen",
    region: "Zwischen Dock und Fenster wechseln",
    cycle: "Nächstes oder vorheriges Fenster",
    app: "Die n-te App im Dock öffnen oder auswählen",
    maximise: "Fenster maximieren",
    down: "Fenster wiederherstellen, dann minimieren",
    snap: "Auf der linken oder rechten Hälfte anordnen",
    close: "Fenster schließen",
    menu: "Fenstermenü: mit den Pfeiltasten verschieben und Größe ändern",
    overview: "Tastenkürzel anzeigen",
    escape: "Menü oder Dialog schließen",
  },
  keys: { ctrl: "Strg", shift: "Umschalt", space: "Leertaste" },
  backup: {
    full: "Das Ziel für die Sicherungen ist voll.",
    fullAdvice: "Schaffe dort Platz oder wähle ein anderes Ziel.",
    failing: "Die Sicherungen schlagen fehl.",
    failingAdvice: "Sieh im Protokoll des Sicherungsdienstes nach.",
    stopped: "Es gibt keine neuen Sicherungen mehr.",
    stoppedAdvice: "Prüfe, ob der Sicherungsdienst läuft.",
    lastGood: (value, unit) =>
      `Die letzte gute ist ${String(value)} ${
        unit === "hour"
          ? value === 1
            ? "Stunde"
            : "Stunden"
          : value === 1
            ? "Tag"
            : "Tage"
      } alt.`,
    never: "Es gibt noch keine gute Sicherung.",
    open: "Sicherungen öffnen",
    close: "Hinweis zu Sicherungen schließen",
  },
};

const ZONES: Record<SnapZone, string> = {
  left: "links angeordnet",
  right: "rechts angeordnet",
  "top-left": "oben links angeordnet",
  "top-right": "oben rechts angeordnet",
  "bottom-left": "unten links angeordnet",
  "bottom-right": "unten rechts angeordnet",
  maximised: "maximiert",
};
