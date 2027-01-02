import type { AccessGained, AccessKept } from "@stube/ui";
import type { Span } from "../reminders.ts";
import type { Texts } from "./index.ts";

const events = (count: number, shown = String(count)) =>
  `${shown} ${count === 1 ? "Termin" : "Termine"}`;
const moreEvents = (count: number) =>
  events(count, `${String(count)} ${count === 1 ? "weiterer" : "weitere"}`);

type SeenBy = keyof Texts["audience"]["alsoFor"];
/** Where an event goes away, by who sees its calendar. */
const where: Record<SeenBy, string> = {
  you: "hier und auf deinem Handy",
  people: "für alle, die diesen Kalender sehen, und auf ihren Handys",
  household: "für alle im Haushalt und auf ihren Handys",
};
const refreshed =
  "Kopien auf ihren Handys verschwinden, wenn diese das nächste Mal abgleichen.";
const unanswered = "Der Server hat nicht geantwortet. Deshalb ist nicht klar,";

/** The question before someone gets a calendar. */
function gains(
  { who, household, guest, role, raised }: AccessGained,
  name: string,
  count: number | undefined,
  shown: string,
): string {
  const subject = household ? "Alle im Haushalt außer Gästen" : who;
  const [sees, sentence] = household ? ["sehen", "können"] : ["sieht", "kann"];
  /** What the person can do with `what`, without its subject. */
  const can = (what: string) =>
    raised
      ? `${sentence} dann ${what} ändern`
      : role === "editor"
        ? `${sees} dann ${what} und ${sentence} ändern, was darin steht`
        : `${sees} dann ${what}`;
  const now = guest
    ? `${who} ist Gast und sieht „${name}“ jetzt nicht. Das ändert sich mit einer Mitgliedschaft im Haushalt: `
    : "";
  if (count === 0)
    return `${now || `In „${name}“ sind noch keine Termine. `}${subject} ${can("alles, was dazukommt")}.${household ? " Das gilt auch für alle, die später beitreten." : ""}`;
  const all =
    count === undefined
      ? "alle Termine"
      : count === 1
        ? "den einen Termin"
        : `alle ${shown} Termine`;
  const secret =
    count === 1
      ? "Das gilt auch, wenn er als privat markiert ist"
      : "Das gilt auch für Termine, die als privat markiert sind";
  return `${now}${subject} ${can(`${all} in „${name}“`)}. ${secret}${household ? ", und für alle, die später beitreten" : ""}.`;
}

/** The question before a share ends. */
function loses(who: string, kept: AccessKept): string {
  if (kept.throughEveryone)
    return `Nicht mehr mit ${who} teilen? Über „Alle im Haushalt“ bleibt der Kalender für diese Person sichtbar.${kept.losesAdding ? " Ändern kann sie ihn dann nicht mehr." : ""}`;
  if (kept.household)
    return `Nicht mehr mit allen im Haushalt teilen? ${kept.named ? "Wer einzeln ausgewählt wurde, behält den Kalender. Alle anderen sehen" : "Alle anderen sehen"} ihn nicht mehr. ${refreshed}`;
  return `Nicht mehr mit ${who} teilen? Der Kalender ist für diese Person dann nicht mehr sichtbar. ${refreshed}`;
}

const spans: Record<Span, [one: string, many: string]> = {
  week: ["Woche", "Wochen"],
  day: ["Tag", "Tage"],
  hour: ["Stunde", "Stunden"],
  minute: ["Minute", "Minuten"],
};
const span = (count: number, unit: Span) =>
  `${String(count)} ${spans[unit][count === 1 ? 0 : 1]}`;

const amount = (count: number, one: string, many: string) =>
  `${String(count)} ${count === 1 ? one : many}`;
const duration = (seconds: number) => {
  const all = Math.max(1, Math.ceil(seconds));
  return all >= 60
    ? amount(Math.ceil(all / 60), "Minute", "Minuten")
    : amount(all, "Sekunde", "Sekunden");
};

const shareSubject = ({ who, household }: AccessGained) =>
  household ? "Alle im Haushalt außer Gästen" : who;

/** Die Frage vor dem Teilen eines Abos. */
function gainsSubscription(
  gained: AccessGained,
  name: string,
  count: number | undefined,
  shown: string,
): string {
  const { who, household, guest } = gained;
  const subject = shareSubject(gained);
  const opening = guest
    ? `${who} ist Gast und sieht „${name}“ jetzt nicht. `
    : "";
  const lead = guest
    ? `Als Mitglied sieht ${who}`
    : `${subject} ${household ? "sehen" : "sieht"}`;
  if (count === 0)
    return `${opening || `In „${name}“ sind noch keine Termine. `}${lead} dann alles, was dazukommt.${household ? " Das gilt auch für alle, die später beitreten." : ""}`;
  const all =
    count === undefined
      ? "alle Termine"
      : count === 1
        ? "den einen Termin"
        : `alle ${shown} Termine`;
  const tail =
    count === 1
      ? "auch was später hinzugefügt wird"
      : "auch die, die später hinzugefügt werden";
  return `${opening}${lead} ${all} in „${name}“, ${tail}.${household ? " Das gilt auch für alle, die später beitreten." : ""}`;
}

const units = {
  daily: "Tage",
  weekly: "Wochen",
  monthly: "Monate",
  yearly: "Jahre",
};

/** Calendar in German with "du"; `de-formal.ts` has the texts that differ with "Sie". */
export const de: Texts = {
  calendar: "Kalender",
  calendars: "Kalender",
  untitled: "Ohne Titel",
  cancelled: "Abgesagt",
  close: "Schließen",
  edit: "Bearbeiten",
  cancel: "Abbrechen",
  tryAgain: "Noch einmal versuchen",
  refresh: "Neu laden",
  events,
  names: { shared: "Haushalt", private: "Privat" },
  birthdays: {
    name: "Geburtstage",
    openContact: "Kontakt öffnen",
    when: (age) =>
      age == null ? "Geburtstag" : `Geburtstag, wird ${String(age)}`,
  },
  views: {
    legend: "Ansicht",
    day: "Tag",
    work: "Arbeitswoche",
    week: "Woche",
    month: "Monat",
  },
  steps: {
    today: "Heute",
    previous: {
      day: "Vorheriger Tag",
      week: "Vorherige Woche",
      month: "Vorheriger Monat",
    },
    next: {
      day: "Nächster Tag",
      week: "Nächste Woche",
      month: "Nächster Monat",
    },
  },
  page: {
    newEvent: "Neuer Termin",
    chooseCalendars: (hidden) =>
      `Kalender${hidden ? `, ${String(hidden)} ausgeblendet` : ""}`,
    more: "Weitere Aktionen",
    import: "Importieren",
    connect: "Handy verbinden",
    connectElsewhere:
      "Öffne die Einstellungen im Web und wähle „App-Passwörter und Token“.",
    saveAsFile: (name) => `${name} als Datei speichern`,
    deletedCalendars: "Gelöschte Kalender",
    localTime: (zone) => `Ortszeit · ${zone}`,
    incomplete: (several) =>
      `Hier fehlen Termine. Sie sind zu aufwendig oder nicht lesbar.${
        several ? " Es kann helfen, einen Kalender auszublenden." : ""
      } Im Kalender wurde nichts geändert.`,
    loading: "Kalender wird geladen",
    opening: "Termin wird geöffnet",
    loadFailed: "Der Kalender konnte nicht geladen werden",
  },
  day: {
    today: "heute",
    none: "keine Termine",
    maybeMissing: "vielleicht fehlen Termine",
    atLeast: (known) => `mindestens ${known}`,
    empty: "Keine Termine an diesem Tag",
    emptyShown: "Keine Termine in den eingeblendeten Kalendern",
    emptyMaybe: "Vielleicht fehlen Termine an diesem Tag",
    changed: "Geändert",
    repeats: "Wiederholt sich",
  },
  time: {
    tooOften: "Wiederholt sich zu oft, um es zu zeigen",
    allDay: "Ganztägig",
    allDays: (from, to) => `Ganztägig · ${from} – ${to}`,
  },
  hours: {
    label: "Stunden",
    before: "begann am Tag davor",
    after: "geht am nächsten Tag weiter",
    changed: "geändert",
    repeats: "wiederholt sich",
    more: (count, day) => `${String(count)} weitere am ${day}`,
    earlier: (count) => `${moreEvents(count)} früher`,
    later: (count) => `${moreEvents(count)} später`,
  },
  which: {
    description: "Dieser Termin wiederholt sich. Was möchtest du ändern?",
    one: "Nur diesen Tag",
    following: "Diesen und alle folgenden Tage",
    all: "Alle Tage",
  },
  menu: {
    of: (name) => `Aktionen für ${name}`,
    newHere: "Neuer Termin hier",
    open: "Öffnen",
    openOne: "Diesen Tag öffnen",
    openFollowing: "Diesen und alle folgenden Tage öffnen",
    openAll: "Alle Tage öffnen",
    moveTo: (name) => `Nach ${name} verschieben`,
    moveAllTo: (name) => `Alle Tage nach ${name} verschieben`,
    delete: "Termin löschen",
    deleteOne: "Diesen Tag löschen",
    deleteFollowing: "Diesen und alle folgenden Tage löschen",
    deleteAll: "Alle Tage löschen",
    save: "Als Datei speichern",
    recolour: "Farbe nur für dich ändern",
    takeOver: "Kalender übernehmen",
    leave: "Kalender verlassen",
    hide: "Ausblenden (einen Kalender des Haushalts kannst du nicht verlassen)",
    share: "Kalender teilen",
    rename: "Name oder Farbe ändern",
    deleteCalendar: "Kalender löschen",
    refreshNow: "Jetzt aktualisieren",
    newAddress: "Neue Adresse",
    unsubscribe: "Abo beenden",
  },
  list: {
    label: "Kalender, die zu sehen sind",
    you: "Nur du",
    household: "Mit dem Haushalt geteilt",
    people: "Mit ausgewählten Personen geteilt",
    contacts: "Aus Kontakte",
    from: (name) => `von ${name}`,
    withYou: "mit dir geteilt",
    ownerLeft: "gehört niemandem mehr",
    more: (name) => `Mehr zu ${name}`,
    add: "Neuer Kalender",
    subscribe: "Kalender abonnieren",
  },
  done: {
    saved: "Termin gespeichert",
    moved: "Termin verschoben",
    deleted: "Termin gelöscht",
    calendarAdded: "Kalender hinzugefügt",
    calendarChanged: "Kalender geändert",
    calendarDeleted: "Kalender gelöscht",
    calendarLeft: "Du hast den Kalender verlassen",
    calendarTaken: "Der Kalender gehört jetzt dir",
    calendarRestored: "Kalender wiederhergestellt",
    eventRestored: "Termin wiederhergestellt",
  },
  notices: {
    linkedDayGone: "Diesen Termin gibt es an diesem Tag nicht mehr.",
    linkedGone: "Diesen Termin gibt es im Kalender nicht mehr.",
    eventGone: (title) => `„${title}“ gibt es im Kalender nicht mehr.`,
    dayGone: (title) => `„${title}“ gibt es an diesem Tag nicht mehr.`,
    changedMeanwhile: (title) =>
      `„${title}“ wurde inzwischen geändert. Sieh es dir an und versuche es noch einmal.`,
    openFailed: (title) =>
      `„${title}“ konnte nicht geöffnet werden. Lade die Ansicht neu und versuche es noch einmal.`,
    contactFailed: (title) =>
      `Der Kontakt „${title}“ konnte nicht geöffnet werden. Versuche es noch einmal.`,
    calendarGone: (name) => `„${name}“ gibt es nicht mehr.`,
    cannotTakeOver: (name) => `„${name}“ kannst du jetzt nicht übernehmen.`,
    hideFailed: (name) =>
      `„${name}“ konnte nicht ausgeblendet werden. Versuche es noch einmal.`,
    showFailed: (name) =>
      `„${name}“ konnte nicht eingeblendet werden. Versuche es noch einmal.`,
    cannotChange: (name) =>
      `In ${name} kannst du keine Termine mehr ändern. Deshalb ist nichts passiert.`,
  },
  audience: {
    unknown: "du und andere Personen",
    people: (names, others) => {
      const rest = `${String(others)} weitere ${others === 1 ? "Person" : "Personen"}`;
      const all = ["du", ...names, ...(others ? [rest] : [])];
      return `${all.slice(0, -1).join(", ")} und ${all.at(-1) ?? ""}`;
    },
    you: (what) =>
      `${what === "event" ? "Diesen Termin siehst" : "Diese Termine siehst"} in Stube nur du. Wer den Server betreibt, kommt an die gespeicherten Daten.`,
    chosen: (who, what) =>
      `${what === "event" ? "Diesen Termin" : "Diese Termine"} sehen: ${who}.`,
    household: (what, change) =>
      `Alle im Haushalt außer Gästen können ${what === "event" ? "diesen Termin" : "diese Termine"} sehen${change ? " und ändern" : ""}.`,
    more: (owner) =>
      owner
        ? ` ${owner} kann diesen Kalender mit weiteren Personen teilen.`
        : " Wem der Kalender gehört, kann ihn mit weiteren Personen teilen.",
    alsoFor: {
      you: "",
      people: ", für alle, die diesen Kalender sehen",
      household: ", für alle im Haushalt",
    },
  },
  unanswered: {
    deleted: `${unanswered} ob gelöscht wurde. Versuche es noch einmal: Gelöscht wird nur einmal.`,
    moved: `${unanswered} ob der Termin verschoben wurde. Versuche es noch einmal: Verschoben wird nur einmal.`,
    left: `${unanswered} ob du den Kalender verlassen hast. Versuche es noch einmal: Mehr als einmal geht nicht.`,
    taken: `${unanswered} ob der Kalender dir gehört. Versuche es noch einmal: Übernommen wird nur einmal.`,
    restored: `${unanswered} ob der Kalender wiederhergestellt wurde. Versuche es noch einmal: Das passiert nur einmal.`,
  },
  deleteEvent: {
    title: (name) => `„${name}“ löschen?`,
    titleOn: (name, day) => `„${name}“ am ${day} löschen?`,
    titleFrom: (name, day) => `„${name}“ ab ${day} löschen?`,
    all: (repeats, from) =>
      `Der Termin wird ${repeats ? "mit allen seinen Tagen " : ""}${where[from]} gelöscht. Der Termin lässt sich 30 Tage lang zurückholen.`,
    one: (from) =>
      `Die anderen Tage bleiben. Dieser Tag wird ${where[from]} gelöscht.`,
    following: (from) =>
      `Die Tage davor bleiben. Dieser Tag und alle folgenden werden ${where[from]} gelöscht. Das lässt sich nicht rückgängig machen.`,
  },
  move: {
    title: (name, to) => `„${name}“ nach ${to} verschieben?`,
    allDays: "Alle Tage des Termins werden verschoben. ",
    household: (change) =>
      `Alle im Haushalt außer Gästen sehen ihn dann${change ? " und können ihn ändern" : ""}.`,
    people: (who) => `Dort sehen ihn: ${who}.`,
    others: `Die anderen sehen ihn dann nicht mehr. ${refreshed}`,
    you: "Dort siehst ihn nur du, wie jetzt.",
    lose: (from) =>
      ` Wer ihn nur in ${from} sieht, sieht ihn dann nicht mehr. ${refreshed}`,
    loseChange: (from) =>
      ` Wer ihn in ${from} ändern kann, kann ihn dort vielleicht nur sehen.`,
    reminder: " Seine Erinnerung klingelt dann auch bei ihnen.",
    conflict: (to) =>
      `In ${to} gibt es diesen Termin schon, oder ein früherer Versuch läuft noch. Sieh dort nach, bevor du es noch einmal versuchst.`,
  },
  deleteCalendar: {
    title: (name) => `„${name}“ löschen?`,
    description: (count, shared) =>
      [
        count
          ? `Der Kalender wird mit allem gelöscht, was darin steht: ${count}.`
          : "Der Kalender wird gelöscht. Darin sind keine Termine.",
        ...(shared ? ["Die anderen sehen ihn dann nicht mehr."] : []),
        "Du kannst ihn 30 Tage lang unter „Weitere Aktionen“, „Gelöschte Kalender“ wiederherstellen.",
        ...(shared ? ["Nach dem Wiederherstellen siehst nur du ihn."] : []),
      ].join(" "),
  },
  unsubscribe: {
    title: (name) => `„${name}“ nicht mehr folgen?`,
    description: (count, shown, shared) => {
      const go =
        count === 1
          ? "Der eine Termin verschwindet aus Stube."
          : count
            ? `${shown ?? "Die Termine"} verschwinden aus Stube.`
            : "Die Termine verschwinden aus Stube.";
      return [
        go,
        "Der Kalender selbst bleibt, wie er ist.",
        ...(shared ? ["Die anderen sehen ihn dann nicht mehr."] : []),
        "Du kannst ihn 30 Tage lang unter „Weitere Aktionen“, „Gelöschte Kalender“ wiederherstellen.",
        ...(shared ? ["Nach dem Wiederherstellen siehst nur du ihn."] : []),
      ].join(" ");
    },
  },
  leave: {
    title: (name) => `„${name}“ verlassen?`,
    household: (name, change) =>
      `Damit endet nur die Freigabe mit deinem Namen. „${name}“ siehst du weiter, weil der Kalender mit dem ganzen Haushalt geteilt ist${change ? ". Vielleicht kannst du ihn dann nicht mehr ändern" : ""}.`,
    people: (name) => `Du siehst „${name}“ und seine Termine nicht mehr.`,
    again: (owner) =>
      owner
        ? ` Nur ${owner} kann ihn wieder mit dir teilen.`
        : " Nur wem er gehört, kann ihn wieder mit dir teilen.",
    noOwner:
      " Er gehört niemandem mehr, also kann ihn auch niemand wieder mit dir teilen.",
  },
  takeOver: {
    title: (name) => `„${name}“ übernehmen?`,
    description: (canChange) =>
      `Die Person, der dieser Kalender gehörte, ist nicht mehr da. Er gehört dann dir. Du kannst ${
        canChange ? "ihn" : "seine Termine ändern und ihn"
      } teilen, umbenennen und löschen. Sonst ändert sich für niemanden der Zugriff.`,
    subscription:
      "Die Person, der dieser Kalender gehörte, ist nicht mehr da. Er gehört dann dir. Du kannst ihn teilen, umbenennen und das Abo beenden. Seine Termine bleiben schreibgeschützt. Er wird erst wieder aktualisiert, wenn du eine neue Adresse eingibst. Sonst ändert sich für niemanden der Zugriff.",
    conflict: "Dieser Kalender gehört jetzt schon jemandem.",
    full: "Du hast 20 Kalender hinzugefügt. Mehr kann eine Person nicht hinzufügen. Ein gelöschter zählt mit, bis er endgültig weg ist.",
  },
  deleted: {
    title: "Gelöschte Kalender",
    description:
      "Einen Kalender kannst du 30 Tage lang mit allen seinen Terminen wiederherstellen. Nach dem Wiederherstellen siehst nur du ihn.",
    until: (day) => `, bis ${day}`,
    restore: "Wiederherstellen",
    restoreOne: (name) => `${name} wiederherstellen`,
    none: "Du hast keine gelöschten Kalender.",
    loading: "Gelöschte Kalender werden geladen",
    loadFailed: "Die gelöschten Kalender konnten nicht geladen werden.",
    tooLate: (name) => `„${name}“ lässt sich nicht mehr wiederherstellen.`,
    signedOut:
      "Du bist abgemeldet. Lade die Seite neu und melde dich wieder an.",
  },
  /** Was aus einem Kalender gelöscht oder dort ersetzt wurde. */
  recent: {
    title: "Zuletzt gelöscht",
    in: (calendar) => `Zuletzt gelöscht in ${calendar}`,
    description: (calendar) =>
      `In ${calendar} gelöschte oder ersetzte Termine lassen sich 30 Tage lang wiederherstellen.`,
    deleted: (day, event, until) =>
      `${event ? `Termin am ${event}. ` : ""}Gelöscht am ${day}. Bis ${until}.`,
    replaced: (day, time, event, until) =>
      `${event ? `Termin am ${event}. ` : ""}Fassung vor der Änderung am ${day}, ${time}. Bis ${until}.`,
    none: "In den letzten 30 Tagen wurde aus diesem Kalender nichts gelöscht oder ersetzt.",
    loadFailed: "Die gelöschten Termine konnten nicht geladen werden.",
    question: (name) => `Frühere Fassung von „${name}“ wiederherstellen?`,
    replaces:
      "Falls es den Termin noch gibt, wird seine aktuelle Fassung ersetzt. Die aktuelle Fassung bleibt unter „Zuletzt gelöscht“ erhalten.",
    confirm: "Frühere Fassung wiederherstellen",
    tooLate: (name) => `„${name}“ lässt sich nicht mehr wiederherstellen.`,
    full: (calendar) =>
      `In ${calendar} ist kein Platz mehr. Lösche dort einen Termin, bevor du einen wiederherstellst.`,
    unreadable: (name) =>
      `„${name}“ kann nicht gelesen werden und lässt sich deshalb nicht wiederherstellen.`,
    signedOut:
      "Du bist abgemeldet. Lade die Seite neu und melde dich wieder an.",
    unknown:
      "Der Server hat nicht geantwortet. Deshalb ist nicht klar, ob der Termin wiederhergestellt wurde. Versuche es noch einmal: Wiederhergestellt wird nur einmal.",
  },
  naming: {
    new: "Neuer Kalender",
    change: (name) => `„${name}“ ändern`,
    yours: (name) => `Deine Farbe für „${name}“`,
    aboutNew:
      "Nur du siehst diesen Kalender und was darin steht. Du kannst ihn danach teilen.",
    aboutChange: "Seine Termine bleiben, wie sie sind.",
    aboutYours:
      "Nur du siehst ihn in dieser Farbe, auf allen deinen Geräten. Für andere ändert sich nichts.",
    name: "Name",
    nameMissing: "Gib dem Kalender einen Namen.",
    colour: "Farbe",
    colours: {
      teal: "Türkis",
      blue: "Blau",
      purple: "Lila",
      pink: "Rosa",
      red: "Rot",
      orange: "Orange",
      green: "Grün",
      grey: "Grau",
    },
    own: (colour) => `Farbe des Kalenders (${colour})`,
    save: "Speichern",
    add: "Kalender hinzufügen",
    tooOld:
      "Dieser Versuch ist zu lange her, um ihn zu wiederholen, und hat vielleicht geklappt. Sieh in deinen Kalendern nach, bevor du noch einmal speicherst.",
    signedOut:
      "Du bist abgemeldet. Deshalb lässt sich hier nichts speichern. Lade die Seite neu und melde dich wieder an.",
    changeUnknown:
      "Es ist nicht klar, ob gespeichert wurde. Vielleicht ist die Änderung schon da. Versuche es noch einmal: Geändert wird nur einmal.",
    addUnknown:
      "Es ist nicht klar, ob gespeichert wurde. Vielleicht gibt es den Kalender schon. Versuche es noch einmal: Hinzugefügt wird er nur einmal.",
  },
  file: {
    saved: (name) => `${name} wurde gespeichert.`,
    failed: (name) =>
      `${name} konnte nicht gespeichert werden. Versuche es noch einmal.`,
    oldHub:
      "Diese Version von Hub kann keinen Kalender speichern. Aktualisiere Hub oder öffne Stube im Browser.",
    named: (name) => `Kalender ${name}`,
  },
  sharing: {
    title: (name) => `„${name}“ teilen`,
    description:
      "„Ansehen“ heißt, die Termine zu sehen. „Ändern“ heißt auch, sie hinzuzufügen, zu ändern und zu löschen. Nur du kannst den Kalender teilen, umbenennen oder löschen.",
    roles: { viewer: "Ansehen", editor: "Ändern" },
    done: "Fertig",
    gains,
    loses,
  },
  subscription: {
    label: "Abonniert",
    state: {
      waiting: "Die erste Abfrage läuft",
      failing: "Aktualisierung fehlgeschlagen",
      stopped: "Wird nicht mehr aktualisiert",
      unknown: "Status unbekannt",
    },
    stoppedOwner: "Gib im Menü des Kalenders eine neue Adresse ein.",
    refreshed: (day, time) => `Zuletzt aktualisiert ${day} um ${time}`,
    today: "heute",
    yesterday: "gestern",
    on: (date) => `am ${date}`,
    server: (server, answeredBy) =>
      answeredBy ? `${server}, beantwortet von ${answeredBy}` : server,
    privateEvents: (count, shown) =>
      `${shown} private ${count === 1 ? "Termin wird" : "Termine werden"} nicht angezeigt`,
    skippedEvents: (count, shown) =>
      `${shown} ${count === 1 ? "Termin konnte" : "Termine konnten"} nicht gelesen werden`,
    problems: {
      address:
        "Stube liest diese Adresse nicht. Es liest nur öffentliche HTTPS-Adressen. Bitte im Menü des Kalenders eine neue Adresse eingeben.",
      unreachable:
        "Stube konnte den Server nicht erreichen. Es versucht es jede Stunde erneut. Bitte die Adresse beim Herausgeber prüfen oder im Menü des Kalenders eine neue Adresse eingeben.",
      answer:
        "Der Server hat mit einem Fehler geantwortet. Stube versucht es jede Stunde erneut. Bitte später noch einmal mit „Jetzt aktualisieren“ versuchen oder die Adresse beim Herausgeber prüfen.",
      not_calendar:
        "Die Adresse führt nicht zu einem Kalender. Die Antwort ist vielleicht eine Webseite. Bitte im Menü des Kalenders die Adresse der Kalenderdatei eingeben.",
      too_large:
        "Der Kalender ist zu groß für Stube. Bitte beim Herausgeber einen kleineren Kalender anfragen oder eine andere Adresse eingeben.",
      damaged:
        "Dieser Kalender kann nicht vollständig gelesen werden. Es wurde nichts geändert. Der Herausgeber sollte die Datei prüfen.",
      no_uid:
        "Im Kalender gibt es einen Termin ohne brauchbare ID. Es wurde nichts geändert. Der Herausgeber sollte jedem Termin eine UID geben.",
      private:
        "Stube kann nicht erkennen, welche Termine privat sind, und hat diesen Kalender deshalb nicht gelesen. Es wurde nichts geändert. Der Herausgeber sollte private Termine klar kennzeichnen.",
      empty:
        "Der Kalender ist leer, deshalb hat Stube die Termine behalten. Der Herausgeber hat ihn vielleicht versehentlich geleert. Bitte beim Herausgeber nachfragen oder das Abo im Menü des Kalenders beenden.",
      delayed:
        "Stube konnte diesen Kalender längere Zeit nicht lesen. Es versucht es jede Stunde erneut.",
      sealed:
        "Stube kann die gespeicherte Adresse nicht öffnen. Die Termine bleiben. Bitte im Menü des Kalenders eine neue Adresse eingeben.",
      unknown:
        "Stube konnte diesen Kalender nicht aktualisieren. Bitte später noch einmal mit „Jetzt aktualisieren“ versuchen oder im Menü des Kalenders eine neue Adresse eingeben.",
    },
    address: "Adresse",
    addressNote:
      "Der Server kann Stube an einen anderen öffentlichen Server weiterreichen. Jeder davon erfährt die Internetadresse deines Zuhauses.",
    newAddress: {
      title: (name) => `Neue Adresse für „${name}“`,
      description:
        "Name, Farbe und Freigaben bleiben. Stube liest die alte Adresse nicht mehr und liest die neue. Bis zum ersten erfolgreichen Lesen bleiben die alten Termine; danach sind es die der neuen Adresse.",
      save: "Adresse ändern",
      invalid:
        "Gib die HTTPS-Adresse eines öffentlichen Kalenders ein. Sie darf keinen Benutzernamen und kein Passwort brauchen und nicht im Heimnetz liegen.",
      signedOut:
        "Du bist abgemeldet. Deshalb lässt sich die Adresse hier nicht speichern. Lade die Seite neu und melde dich wieder an.",
      tooOld:
        "Dieser Versuch ist zu lange her, um ihn zu wiederholen, und hat vielleicht geklappt. Bitte zuerst nachsehen, ob die neue Adresse schon gilt.",
      unknown:
        "Es ist nicht klar, ob die Adresse gespeichert wurde. Vielleicht gilt sie schon. Noch einmal versuchen: Geändert wird nur einmal.",
    },
    subscribe: {
      title: "Kalender abonnieren",
      about:
        "Nur du siehst diesen Kalender in Stube, und du kannst ihn danach teilen.",
      secret:
        "Die Adresse kann ein Geheimnis enthalten. Stube zeigt sie danach nicht mehr.",
      notAdded: "Es wurde nichts hinzugefügt.",
      save: "Abonnieren",
      guest: "Nur Mitglieder des Haushalts können einen Kalender abonnieren.",
      back: "Zurück zum Kalender",
      nameInvalid:
        "Gib dem Kalender einen Namen aus 1 bis 60 Zeichen, ohne unsichtbare Zeichen, und nicht „Private“ oder „Household“.",
      check: "Prüfe die Eingaben und versuche es noch einmal.",
      full: "Du hast 20 Kalender hinzugefügt. Mehr kann eine Person nicht hinzufügen. Ein gelöschter zählt mit, bis er endgültig weg ist.",
      signedOut:
        "Du bist abgemeldet. Deshalb lässt sich der Kalender hier nicht abonnieren. Lade die Seite neu und melde dich wieder an.",
      tooOld:
        "Dieser Versuch ist zu lange her, um ihn zu wiederholen, und hat vielleicht geklappt. Sieh in deinen Kalendern nach, bevor du es noch einmal versuchst.",
      unknown:
        "Es ist nicht klar, ob abonniert wurde. Vielleicht gibt es den Kalender schon. Versuche es noch einmal: Hinzugefügt wird er nur einmal.",
      refusedLeft:
        "Der Kalender wurde nicht hinzugefügt. Abonniere ihn noch einmal und prüfe dabei Adresse und Namen.",
      unknownLeft:
        "Es ist nicht klar, ob das Abonnieren geklappt hat. Der Kalender ist vielleicht schon da. Sieh in deinen Kalendern nach, bevor du noch einmal abonnierst.",
    },
    refreshing: "Wird aktualisiert …",
    rateLimited: (seconds) =>
      `Du hast Stube zu oft Kalender lesen lassen. Du kannst es in ${duration(seconds)} erneut versuchen.`,
    refreshFailed:
      "Die Aktualisierung konnte nicht gestartet werden. Bitte die Verbindung prüfen und noch einmal versuchen.",
    followFailed:
      "Die Kalender konnten nicht geladen werden, während auf die neuen Termine gewartet wurde.",
    announce: {
      reading: (name) => `Stube liest „${name}“.`,
      address: (name) => `Die Adresse wurde geändert. Stube liest „${name}“.`,
      updated: (name) => `„${name}“ wurde aktualisiert.`,
      failed: (name) => `„${name}“ konnte nicht aktualisiert werden.`,
      waiting: (name) => `Stube liest „${name}“ noch.`,
      checked: (name) => `Bisher nichts Neues von „${name}“.`,
    },
    sharing: {
      description:
        "Wer den Kalender sieht, sieht nur seine Termine. Teilen, umbenennen und das Abo beenden kann nur, wem er gehört.",
      gains: gainsSubscription,
    },
  },
  event: {
    onlyDay: (day) => `Nur ${day}`,
    allDays: "Alle Tage dieses Termins. Das Datum ist das des ersten Tages.",
    following: (day) =>
      `Dieser und alle folgenden Tage, ab ${day}. Die Tage davor bleiben, wie sie sind.`,
    unreadable:
      "Stube kann die Einzelheiten dieses Termins nicht zeigen. Die App, aus der er kommt, kann es.",
    unreadableChange:
      "Stube kann die Einzelheiten dieses Termins nicht zeigen. Ändere ihn in der App, aus der er kommt. Löschen kannst du ihn hier.",
    readOnly: (calendar) =>
      `Termine in ${calendar} kannst du sehen, aber nicht ändern.`,
    subscribed:
      "Dieser Termin stammt aus einem abonnierten Kalender und kann hier nicht geändert werden.",
    ask: (owner) => `Frag ${owner}, wenn du etwas ändern möchtest.`,
    askOwner: "Frag die Person, die den Kalender teilt.",
  },
  fields: {
    title: "Titel",
    calendar: "Kalender",
    allDay: "Ganztägig",
    firstDay: "Erster Tag",
    lastDay: "Letzter Tag",
    startsOn: "Beginnt am",
    startsAt: "Beginnt um",
    endsOn: "Endet am",
    endsAt: "Endet um",
    when: "Wann",
    starts: "Beginn",
    ends: "Ende",
    timeZone: "Zeitzone",
    changeTimeZone: "Zeitzone ändern",
    zoneTime: (zone) => `Zeit in ${zone}`,
    everywhere: "Überall dieselbe Uhrzeit",
    twoZones: (start, end) => `Beginn: ${start}, Ende: ${end}`,
    repeats: "Wiederholung",
    reminders: "Erinnerungen",
    place: "Ort",
    notes: "Notizen",
    none: "Nichts",
  },
  wrong: {
    title: "Gib einen Titel ein.",
    years: "Wähle ein Datum von 1800 bis 2200.",
    start: "Gib an, wann der Termin beginnt.",
    end: "Gib an, wann der Termin endet.",
    endFirst: "Das Ende muss nach dem Beginn liegen.",
    interval: "Gib eine Zahl von 1 bis 999 ein.",
    until: "Wähle ein Datum, das nicht vor dem Beginn liegt.",
    count: "Gib eine Zahl von 1 bis 9.999 ein.",
    reminderLate:
      "Das ist nach dem Beginn. Wähle eine andere Zeit oder keine Erinnerung.",
    reminderTwice: "Zu dieser Zeit gibt es schon eine Erinnerung.",
  },
  repeat: {
    never: "Keine Wiederholung",
    daily: "Jeden Tag",
    weekly: "Jede Woche",
    monthly: "Jeden Monat",
    yearly: "Jedes Jahr",
    custom: "Nach einer eigenen Regel",
    customBefore: "Nach einer eigenen Regel, wie bisher",
    before: "Wie bisher",
    interval: {
      daily: "Abstand in Tagen",
      weekly: "Abstand in Wochen",
      monthly: "Abstand in Monaten",
      yearly: "Abstand in Jahren",
    },
    every: (interval, unit) => `Alle ${interval} ${units[unit]}`,
    on: (days) => `am ${days}`,
    until: (day) => `bis ${day}`,
    times: (count) => `${String(count)}-mal`,
    weekdays: "An diesen Tagen",
    stops: "Endet",
    stopsNever: "Nie",
    stopsUntil: "An einem bestimmten Tag",
    stopsCount: "Nach einer Anzahl",
    lastDay: "Letzter möglicher Tag",
    count: "Wie oft",
    shortMonths: (day) =>
      `Monate ohne einen ${String(day)}. Tag werden ausgelassen.`,
    leapYears:
      "Den 29. Februar gibt es nur in Schaltjahren. Andere Jahre werden ausgelassen.",
  },
  reminders: {
    label: "Erinnerungen",
    one: (number) =>
      number > 1 ? `Erinnerung ${String(number)}` : "Erinnerung",
    none: "Keine Erinnerung",
    add: "Weitere Erinnerung hinzufügen",
    rings: (alone) =>
      `Klingelt auf Handys und Computern, die diesen Kalender haben${
        alone ? "" : ", bei allen, die ihn sehen"
      }. Stube selbst klingelt nicht.`,
    own: (days) =>
      days === 1
        ? "1 Tag wurde einzeln geändert. Er behält seine eigenen Erinnerungen."
        : `${String(days)} Tage wurden einzeln geändert. Sie behalten ihre eigenen Erinnerungen.`,
    otherApp: "Von einer anderen App eingestellt",
    otherAppStays:
      "Ein Handy oder eine andere App hat eine Erinnerung hinzugefügt. Sie bleibt, wie sie ist.",
    atStart: "Zum Beginn",
    before: (count, unit) => `${span(count, unit)} vorher`,
    after: (count, unit) => `${span(count, unit)} nach dem Beginn`,
    onDay: (time) => `Am selben Tag um ${time}`,
    dayBefore: (count, unit, time) => `${span(count, unit)} vorher um ${time}`,
    dayAfter: (count, unit, time) => `${span(count, unit)} danach um ${time}`,
  },
  form: {
    save: "Speichern",
    keep: "Weiter bearbeiten",
    entered: "Das hattest du eingegeben:",
    dayGone:
      "Diesen Termin gibt es an diesem Tag nicht mehr. Deshalb wurde nichts gespeichert.",
    gone: "Diesen Termin gibt es im Kalender nicht mehr. Deshalb wurde nichts gespeichert.",
    newer: {
      saved:
        "Jemand anderes hat diesen Termin inzwischen geändert. Deshalb wurde nichts gespeichert. Das hier ist die neuere Fassung.",
      moved:
        "Jemand anderes hat diesen Termin inzwischen geändert. Deshalb wurde nichts verschoben. Das hier ist die neuere Fassung.",
      deleted:
        "Jemand anderes hat diesen Termin inzwischen geändert. Deshalb wurde nichts gelöscht. Das hier ist die neuere Fassung.",
    },
    idle: "Noch ist nichts geändert. Gib es noch einmal ein und speichere, oder wähle „Abbrechen“, um die neuere Fassung zu behalten.",
    moveSomewhere: "Verschieben nach …",
    saveFirst: "Speichere deine Änderungen, bevor du den Termin verschiebst.",
    nothingSaved: "Es wurde nichts gespeichert.",
    tooOld:
      "Dieser Versuch ist zu lange her, um ihn zu wiederholen, und hat vielleicht geklappt. Sieh im Kalender nach dem Termin, bevor du noch einmal speicherst.",
    cannotChange: (calendar) =>
      `In ${calendar} kannst du keine Termine mehr ändern. Deshalb wurde nichts gespeichert.`,
    cannotUse: (calendar) =>
      `${calendar} kannst du nicht mehr benutzen. Deshalb wurde nichts verschoben.`,
    signedOut:
      "Du bist abgemeldet. Deshalb lässt sich hier nichts speichern. Was du eingegeben hast, bleibt auf dieser Seite. Kopiere, was du brauchst. Lade dann die Seite neu und melde dich wieder an.",
    changeUnknown:
      "Es ist nicht klar, ob gespeichert wurde. Vielleicht steht die Änderung schon im Kalender. Versuche es noch einmal: Geändert wird nur einmal.",
    addUnknown:
      "Es ist nicht klar, ob gespeichert wurde. Vielleicht steht der Termin schon im Kalender. Versuche es noch einmal: Hinzugefügt wird er nur einmal.",
    failed:
      "Das konnte nicht gespeichert werden. Prüfe deine Verbindung und versuche es noch einmal.",
    lose: {
      title: (days) =>
        days === 1
          ? "1 geänderten Tag verlieren?"
          : `${String(days)} geänderte Tage verlieren?`,
      description: (days) =>
        `${days === 1 ? "Dieser Tag wurde" : "Diese Tage wurden"} einzeln geändert, hinzugefügt oder gelöscht. Der neue Beginn oder die neue Wiederholung ersetzt das`,
      save: "Trotzdem speichern",
    },
    discard: {
      title: "Eingaben verwerfen?",
      description: "Sie sind nicht gespeichert.",
      do: "Verwerfen",
    },
  },
  import: {
    title: "Kalender importieren",
    intro:
      "Exportiere den Kalender aus deiner anderen Kalender-App als .ics-Datei. Wähle diese Datei hier aus. Bevor etwas gespeichert wird, siehst du, was dazukäme.",
    into: "Importieren in",
    file: "Kalenderdatei",
    choose: "Datei auswählen",
    chooseOther: "Andere Datei auswählen",
    reading: "Datei wird gelesen",
    readingNote: "Die Datei wird gelesen. Noch ist nichts gespeichert.",
    importing: "Wird importiert",
    importingNote: (shown) =>
      `Import läuft: ${shown}. Das kann eine Minute dauern.`,
    new: (count, number) =>
      count
        ? `${number} ${count === 1 ? "neuer Termin" : "neue Termine"}`
        : "Keine neuen Termine",
    same: (count, shown) => `${shown} ${count === 1 ? "ist" : "sind"} schon da`,
    different: (count, shown) =>
      `${shown} ${count === 1 ? "ist" : "sind"} schon da, in der Datei aber anders`,
    keep: "So lassen wie in Stube",
    replace: "Durch die Datei ersetzen",
    replaceNote: "Was seitdem in Stube geändert wurde, geht verloren",
    withPrivate: (shown) => `Als privat markierte Termine mitnehmen: ${shown}`,
    withUnclearPrivate: (count, shown) =>
      count === 1
        ? `Auch ${shown} mitnehmen, der privat sein kann`
        : `Auch ${shown} mitnehmen, von denen einige privat sein können`,
    withUnclearNote: "Andere sehen dann auch private Termine.",
    withPrivateNote: "Sie sind dann nicht mehr privat.",
    do: (shown) => `${shown} importieren`,
    nothing: "Nichts zu importieren",
    finished: "Import fertig",
    added: (shown, calendar) => `${shown} in ${calendar} hinzugefügt`,
    replaced: (shown) => `${shown} ersetzt`,
    wasSame: (count, shown) =>
      `${shown} ${count === 1 ? "war" : "waren"} schon da`,
    kept: (shown) =>
      `${shown} wie in Stube gelassen, obwohl die Datei davon abweicht`,
    show: "Kalender anzeigen",
    tooLarge:
      "Diese Datei ist größer als 32 MiB. Speichere in der anderen Kalender-App einen kürzeren Zeitraum.",
    unreadable:
      "Diese Datei konnte nicht gelesen werden. Wähle sie noch einmal aus.",
    signedOut:
      "Du bist abgemeldet. Deshalb lässt sich hier nichts importieren. Lade die Seite neu, melde dich wieder an und wähle die Datei noch einmal aus. Termine, die schon da sind, kommen nicht doppelt dazu.",
    unknown:
      "Es kam keine Antwort. Vielleicht stehen die Termine schon im Kalender. Versuche es noch einmal: Termine, die schon da sind, kommen nicht doppelt dazu.",
    checkFailed:
      "Die Datei konnte nicht geprüft werden. Prüfe deine Verbindung und versuche es noch einmal. Es wurde nichts importiert.",
    leftOut: "Ausgelassen",
    line: (number) => `Zeile ${number}`,
    noTitle: "Ohne Titel",
    more: (number) => `und ${number} weitere`,
    reasons: {
      private: {
        one: "als privat markierter Termin",
        many: "als privat markierte Termine",
        why: "In einen Kalender, den andere sehen, kommen sie nur, wenn du sie mitnimmst.",
      },
      may_be_private: {
        one: "Termin, der privat sein kann",
        many: "Termine, die privat sein können",
        why: "Stube kann nicht erkennen, welche Termine in dieser Datei privat sind. In einen Kalender, den andere sehen, kommen sie nur, wenn du sie mitnimmst.",
      },
      task: {
        one: "Aufgabe",
        many: "Aufgaben",
        why: "In einem Kalender stehen nur Termine.",
      },
      journal: {
        one: "Journaleintrag",
        many: "Journaleinträge",
        why: "In einem Kalender stehen nur Termine.",
      },
      repeated: {
        one: "doppelter Termin",
        many: "doppelte Termine",
        why: "Derselbe Termin steht weiter vorn in der Datei.",
      },
      too_large: {
        one: "zu großer Termin",
        many: "zu große Termine",
        why: "Sie haben mehr Text oder geänderte Tage, als Stube speichern kann.",
      },
      unreadable: {
        one: "beschädigter Eintrag",
        many: "beschädigte Einträge",
        why: "Stube kann sie nicht lesen. Sieh sie dir in der anderen Kalender-App an.",
      },
      other: {
        one: "anderer Eintrag",
        many: "andere Einträge",
        why: "Das sind keine Termine.",
      },
    },
  },
};
