import { de } from "./de.ts";
import type { Texts } from "./index.ts";

const unanswered = "Der Server hat nicht geantwortet. Deshalb ist nicht klar,";

const duration = (seconds: number) => {
  const all = Math.max(1, Math.ceil(seconds));
  const part = (count: number, one: string, many: string) =>
    `${String(count)} ${count === 1 ? one : many}`;
  return all >= 60
    ? part(Math.ceil(all / 60), "Minute", "Minuten")
    : part(all, "Sekunde", "Sekunden");
};

/** The one place where a deletion speaks to the person. */
const formal = (words: string) => words.replace("deinem Handy", "Ihrem Handy");

/** German with "Sie": only the texts that differ from `de.ts`. */
export const deFormal: Texts = {
  ...de,
  page: {
    ...de.page,
    connectElsewhere:
      "Öffnen Sie die Einstellungen im Web und wählen Sie „App-Passwörter und Token“.",
  },
  which: {
    ...de.which,
    description: "Dieser Termin wiederholt sich. Was möchten Sie ändern?",
  },
  menu: {
    ...de.menu,
    recolour: "Farbe nur für Sie ändern",
    hide: "Ausblenden (einen Kalender des Haushalts können Sie nicht verlassen)",
  },
  list: { ...de.list, you: "Nur Sie", withYou: "mit Ihnen geteilt" },
  done: {
    ...de.done,
    calendarLeft: "Sie haben den Kalender verlassen",
    calendarTaken: "Der Kalender gehört jetzt Ihnen",
  },
  notices: {
    ...de.notices,
    changedMeanwhile: (title) =>
      `„${title}“ wurde inzwischen geändert. Sehen Sie es sich an und versuchen Sie es noch einmal.`,
    openFailed: (title) =>
      `„${title}“ konnte nicht geöffnet werden. Laden Sie die Ansicht neu und versuchen Sie es noch einmal.`,
    contactFailed: (title) =>
      `Der Kontakt „${title}“ konnte nicht geöffnet werden. Versuchen Sie es noch einmal.`,
    cannotTakeOver: (name) => `„${name}“ können Sie jetzt nicht übernehmen.`,
    hideFailed: (name) =>
      `„${name}“ konnte nicht ausgeblendet werden. Versuchen Sie es noch einmal.`,
    showFailed: (name) =>
      `„${name}“ konnte nicht eingeblendet werden. Versuchen Sie es noch einmal.`,
    cannotChange: (name) =>
      `In ${name} können Sie keine Termine mehr ändern. Deshalb ist nichts passiert.`,
  },
  audience: {
    ...de.audience,
    unknown: "Sie und andere Personen",
    people: (names, others) =>
      de.audience.people(names, others).replace(/^du/, "Sie"),
    you: (what) =>
      `${what === "event" ? "Diesen Termin sehen" : "Diese Termine sehen"} in Stube nur Sie. Wer den Server betreibt, kommt an die gespeicherten Daten.`,
  },
  unanswered: {
    deleted: `${unanswered} ob gelöscht wurde. Versuchen Sie es noch einmal: Gelöscht wird nur einmal.`,
    moved: `${unanswered} ob der Termin verschoben wurde. Versuchen Sie es noch einmal: Verschoben wird nur einmal.`,
    left: `${unanswered} ob Sie den Kalender verlassen haben. Versuchen Sie es noch einmal: Mehr als einmal geht nicht.`,
    taken: `${unanswered} ob der Kalender Ihnen gehört. Versuchen Sie es noch einmal: Übernommen wird nur einmal.`,
    restored: `${unanswered} ob der Kalender wiederhergestellt wurde. Versuchen Sie es noch einmal: Das passiert nur einmal.`,
  },
  move: {
    ...de.move,
    you: "Dort sehen ihn nur Sie, wie jetzt.",
    conflict: (to) =>
      `In ${to} gibt es diesen Termin schon, oder ein früherer Versuch läuft noch. Sehen Sie dort nach, bevor Sie es noch einmal versuchen.`,
  },
  deleteEvent: {
    ...de.deleteEvent,
    all: (repeats, from) => formal(de.deleteEvent.all(repeats, from)),
    one: (from) => formal(de.deleteEvent.one(from)),
    following: (from) => formal(de.deleteEvent.following(from)),
  },
  deleteCalendar: {
    ...de.deleteCalendar,
    description: (count, shared) =>
      de.deleteCalendar
        .description(count, shared)
        .replace("Du kannst ihn", "Sie können ihn")
        .replace("siehst nur du ihn", "sehen nur Sie ihn"),
  },
  unsubscribe: {
    ...de.unsubscribe,
    description: (count, shown, shared) =>
      de.unsubscribe
        .description(count, shown, shared)
        .replace("Du kannst ihn", "Sie können ihn")
        .replace("siehst nur du ihn", "sehen nur Sie ihn"),
  },
  leave: {
    ...de.leave,
    household: (name, change) =>
      `Damit endet nur die Freigabe mit Ihrem Namen. „${name}“ sehen Sie weiter, weil der Kalender mit dem ganzen Haushalt geteilt ist${change ? ". Vielleicht können Sie ihn dann nicht mehr ändern" : ""}.`,
    people: (name) => `Sie sehen „${name}“ und seine Termine nicht mehr.`,
    again: (owner) =>
      owner
        ? ` Nur ${owner} kann ihn wieder mit Ihnen teilen.`
        : " Nur wem er gehört, kann ihn wieder mit Ihnen teilen.",
    noOwner:
      " Er gehört niemandem mehr, also kann ihn auch niemand wieder mit Ihnen teilen.",
  },
  takeOver: {
    ...de.takeOver,
    description: (canChange) =>
      `Die Person, der dieser Kalender gehörte, ist nicht mehr da. Er gehört dann Ihnen. Sie können ${
        canChange ? "ihn" : "seine Termine ändern und ihn"
      } teilen, umbenennen und löschen. Sonst ändert sich für niemanden der Zugriff.`,
    subscription:
      "Die Person, der dieser Kalender gehörte, ist nicht mehr da. Er gehört dann Ihnen. Sie können ihn teilen, umbenennen und das Abo beenden. Seine Termine bleiben schreibgeschützt. Er wird erst wieder aktualisiert, wenn Sie eine neue Adresse eingeben. Sonst ändert sich für niemanden der Zugriff.",
    full: "Sie haben 20 Kalender hinzugefügt. Mehr kann eine Person nicht hinzufügen. Ein gelöschter zählt mit, bis er endgültig weg ist.",
  },
  deleted: {
    ...de.deleted,
    description:
      "Einen Kalender können Sie 30 Tage lang mit allen seinen Terminen wiederherstellen. Nach dem Wiederherstellen sehen nur Sie ihn.",
    none: "Sie haben keine gelöschten Kalender.",
    signedOut:
      "Sie sind abgemeldet. Laden Sie die Seite neu und melden Sie sich wieder an.",
  },
  recent: {
    ...de.recent,
    full: (calendar) =>
      `In ${calendar} ist kein Platz mehr. Löschen Sie dort einen Termin, bevor Sie einen wiederherstellen.`,
    unreadable: (name) =>
      `„${name}“ kann nicht gelesen werden und lässt sich deshalb nicht wiederherstellen.`,
    signedOut:
      "Sie sind abgemeldet. Laden Sie die Seite neu und melden Sie sich wieder an.",
    unknown:
      "Der Server hat nicht geantwortet. Deshalb ist nicht klar, ob der Termin wiederhergestellt wurde. Versuchen Sie es noch einmal: Wiederhergestellt wird nur einmal.",
  },
  naming: {
    ...de.naming,
    nameMissing: "Geben Sie dem Kalender einen Namen.",
    yours: (name) => `Ihre Farbe für „${name}“`,
    aboutNew:
      "Nur Sie sehen diesen Kalender und was darin steht. Sie können ihn danach teilen.",
    aboutYours:
      "Nur Sie sehen ihn in dieser Farbe, auf allen Ihren Geräten. Für andere ändert sich nichts.",
    tooOld:
      "Dieser Versuch ist zu lange her, um ihn zu wiederholen, und hat vielleicht geklappt. Sehen Sie in Ihren Kalendern nach, bevor Sie noch einmal speichern.",
    signedOut:
      "Sie sind abgemeldet. Deshalb lässt sich hier nichts speichern. Laden Sie die Seite neu und melden Sie sich wieder an.",
    changeUnknown:
      "Es ist nicht klar, ob gespeichert wurde. Vielleicht ist die Änderung schon da. Versuchen Sie es noch einmal: Geändert wird nur einmal.",
    addUnknown:
      "Es ist nicht klar, ob gespeichert wurde. Vielleicht gibt es den Kalender schon. Versuchen Sie es noch einmal: Hinzugefügt wird er nur einmal.",
  },
  file: {
    ...de.file,
    failed: (name) =>
      `${name} konnte nicht gespeichert werden. Versuchen Sie es noch einmal.`,
    oldHub:
      "Diese Version von Hub kann keinen Kalender speichern. Aktualisieren Sie Hub oder öffnen Sie Stube im Browser.",
  },
  sharing: {
    ...de.sharing,
    description:
      "„Ansehen“ heißt, die Termine zu sehen. „Ändern“ heißt auch, sie hinzuzufügen, zu ändern und zu löschen. Nur Sie können den Kalender teilen, umbenennen oder löschen.",
  },
  subscription: {
    ...de.subscription,
    stoppedOwner: "Geben Sie im Menü des Kalenders eine neue Adresse ein.",
    addressNote:
      "Der Server kann Stube an einen anderen öffentlichen Server weiterreichen. Jeder davon erfährt die Internetadresse Ihres Zuhauses.",
    newAddress: {
      ...de.subscription.newAddress,
      invalid:
        "Geben Sie die HTTPS-Adresse eines öffentlichen Kalenders ein. Sie darf keinen Benutzernamen und kein Passwort brauchen und nicht im Heimnetz liegen.",
      signedOut:
        "Sie sind abgemeldet. Deshalb lässt sich die Adresse hier nicht speichern. Laden Sie die Seite neu und melden Sie sich wieder an.",
    },
    subscribe: {
      ...de.subscription.subscribe,
      about:
        "Nur Sie sehen diesen Kalender in Stube, und Sie können ihn danach teilen.",
      nameInvalid:
        "Geben Sie dem Kalender einen Namen aus 1 bis 60 Zeichen, ohne unsichtbare Zeichen, und nicht „Private“ oder „Household“.",
      check: "Prüfen Sie die Eingaben und versuchen Sie es noch einmal.",
      full: "Sie haben 20 Kalender hinzugefügt. Mehr kann eine Person nicht hinzufügen. Ein gelöschter zählt mit, bis er endgültig weg ist.",
      signedOut:
        "Sie sind abgemeldet. Deshalb lässt sich der Kalender hier nicht abonnieren. Laden Sie die Seite neu und melden Sie sich wieder an.",
      tooOld:
        "Dieser Versuch ist zu lange her, um ihn zu wiederholen, und hat vielleicht geklappt. Sehen Sie in Ihren Kalendern nach, bevor Sie es noch einmal versuchen.",
      unknown:
        "Es ist nicht klar, ob abonniert wurde. Vielleicht gibt es den Kalender schon. Versuchen Sie es noch einmal: Hinzugefügt wird er nur einmal.",
      refusedLeft:
        "Der Kalender wurde nicht hinzugefügt. Abonnieren Sie ihn noch einmal und prüfen Sie dabei Adresse und Namen.",
      unknownLeft:
        "Es ist nicht klar, ob das Abonnieren geklappt hat. Der Kalender ist vielleicht schon da. Sehen Sie in Ihren Kalendern nach, bevor Sie noch einmal abonnieren.",
    },
    rateLimited: (seconds) =>
      `Sie haben Stube zu oft Kalender lesen lassen. Sie können es in ${duration(seconds)} erneut versuchen.`,
    refreshFailed:
      "Die Aktualisierung konnte nicht gestartet werden. Bitte die Verbindung prüfen und noch einmal versuchen.",
    followFailed:
      "Die Kalender konnten nicht geladen werden, während auf die neuen Termine gewartet wurde.",
  },
  event: {
    ...de.event,
    unreadableChange:
      "Stube kann die Einzelheiten dieses Termins nicht zeigen. Ändern Sie ihn in der App, aus der er kommt. Löschen können Sie ihn hier.",
    readOnly: (calendar) =>
      `Termine in ${calendar} können Sie sehen, aber nicht ändern.`,
    ask: (owner) => `Fragen Sie ${owner}, wenn Sie etwas ändern möchten.`,
    askOwner: "Fragen Sie die Person, die den Kalender teilt.",
  },
  wrong: {
    ...de.wrong,
    title: "Geben Sie einen Titel ein.",
    years: "Wählen Sie ein Datum von 1800 bis 2200.",
    start: "Geben Sie an, wann der Termin beginnt.",
    end: "Geben Sie an, wann der Termin endet.",
    interval: "Geben Sie eine Zahl von 1 bis 999 ein.",
    until: "Wählen Sie ein Datum, das nicht vor dem Beginn liegt.",
    count: "Geben Sie eine Zahl von 1 bis 9.999 ein.",
    reminderLate:
      "Das ist nach dem Beginn. Wählen Sie eine andere Zeit oder keine Erinnerung.",
  },
  form: {
    ...de.form,
    entered: "Das hatten Sie eingegeben:",
    idle: "Noch ist nichts geändert. Geben Sie es noch einmal ein und speichern Sie, oder wählen Sie „Abbrechen“, um die neuere Fassung zu behalten.",
    saveFirst:
      "Speichern Sie Ihre Änderungen, bevor Sie den Termin verschieben.",
    tooOld:
      "Dieser Versuch ist zu lange her, um ihn zu wiederholen, und hat vielleicht geklappt. Sehen Sie im Kalender nach dem Termin, bevor Sie noch einmal speichern.",
    cannotChange: (calendar) =>
      `In ${calendar} können Sie keine Termine mehr ändern. Deshalb wurde nichts gespeichert.`,
    cannotUse: (calendar) =>
      `${calendar} können Sie nicht mehr benutzen. Deshalb wurde nichts verschoben.`,
    signedOut:
      "Sie sind abgemeldet. Deshalb lässt sich hier nichts speichern. Was Sie eingegeben haben, bleibt auf dieser Seite. Kopieren Sie, was Sie brauchen. Laden Sie dann die Seite neu und melden Sie sich wieder an.",
    changeUnknown:
      "Es ist nicht klar, ob gespeichert wurde. Vielleicht steht die Änderung schon im Kalender. Versuchen Sie es noch einmal: Geändert wird nur einmal.",
    addUnknown:
      "Es ist nicht klar, ob gespeichert wurde. Vielleicht steht der Termin schon im Kalender. Versuchen Sie es noch einmal: Hinzugefügt wird er nur einmal.",
    failed:
      "Das konnte nicht gespeichert werden. Prüfen Sie Ihre Verbindung und versuchen Sie es noch einmal.",
  },
  import: {
    ...de.import,
    intro:
      "Exportieren Sie den Kalender aus Ihrer anderen Kalender-App als .ics-Datei. Wählen Sie diese Datei hier aus. Bevor etwas gespeichert wird, sehen Sie, was dazukäme.",
    tooLarge:
      "Diese Datei ist größer als 32 MiB. Speichern Sie in der anderen Kalender-App einen kürzeren Zeitraum.",
    withUnclearPrivate: (count, shown) =>
      count === 1
        ? `Auch ${shown} mitnehmen, der privat sein kann`
        : `Auch ${shown} mitnehmen, von denen einige privat sein können`,
    withUnclearNote: "Andere sehen dann auch private Termine.",
    unreadable:
      "Diese Datei konnte nicht gelesen werden. Wählen Sie sie noch einmal aus.",
    signedOut:
      "Sie sind abgemeldet. Deshalb lässt sich hier nichts importieren. Laden Sie die Seite neu, melden Sie sich wieder an und wählen Sie die Datei noch einmal aus. Termine, die schon da sind, kommen nicht doppelt dazu.",
    unknown:
      "Es kam keine Antwort. Vielleicht stehen die Termine schon im Kalender. Versuchen Sie es noch einmal: Termine, die schon da sind, kommen nicht doppelt dazu.",
    checkFailed:
      "Die Datei konnte nicht geprüft werden. Prüfen Sie Ihre Verbindung und versuchen Sie es noch einmal. Es wurde nichts importiert.",
    reasons: {
      ...de.import.reasons,
      private: {
        ...de.import.reasons.private,
        why: "In einen Kalender, den andere sehen, kommen sie nur, wenn Sie sie mitnehmen.",
      },
      may_be_private: {
        ...de.import.reasons.may_be_private,
        why: "Stube kann nicht erkennen, welche Termine in dieser Datei privat sind. In einen Kalender, den andere sehen, kommen sie nur, wenn Sie sie mitnehmen.",
      },
      unreadable: {
        ...de.import.reasons.unreadable,
        why: "Stube kann sie nicht lesen. Sehen Sie sie sich in der anderen Kalender-App an.",
      },
    },
  },
};
