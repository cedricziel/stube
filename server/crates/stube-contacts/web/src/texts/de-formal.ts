import { de } from "./de.ts";
import type { Texts } from "./index.ts";

const signIn = "Laden Sie die Seite neu und melden Sie sich wieder an.";
/** What to say without a sign-in, and when nobody knows whether something was done. */
const formal = ({ out, unknown }: { out: string; unknown: string }) => ({
  out: out
    .replace("Du bist", "Sie sind")
    .replace("Lade die Seite neu und melde dich wieder an.", signIn),
  unknown: again(unknown),
});
const again = (words: string) =>
  words.replace("Versuche es noch einmal", "Versuchen Sie es noch einmal");

/** German with "Sie": only the texts that differ from `de.ts`. */
export const deFormal: Texts = {
  ...de,
  page: {
    ...de.page,
    connectElsewhere:
      "Öffnen Sie die Einstellungen im Web und wählen Sie „App-Passwörter und Token“.",
    start:
      "Fügen Sie jemanden hinzu, importieren Sie eine Datei aus Ihrer anderen Kontakte-App oder verbinden Sie ein Handy.",
    choose: "Wählen Sie einen Kontakt",
  },
  seen: {
    ...de.seen,
    mixed: (locks) =>
      de.seen.mixed(locks).replace("siehst nur du", "sehen nur Sie"),
    you: "Diese Kontakte sehen in Stube nur Sie.",
    some: (locks) =>
      de.seen.some(locks).replace("siehst nur du", "sehen nur Sie"),
    someShort: (locks) =>
      de.seen.someShort(locks).replace("siehst nur du", "sehen nur Sie"),
  },
  did: {
    ...de.did,
    bookTaken: (name) => `${name} gehört jetzt Ihnen`,
  },
  notices: {
    ...de.notices,
    denied: "Das dürfen Sie nicht mehr. Deshalb wurde nichts geändert.",
    changed: (moving, here) =>
      de.notices
        .changed(moving, here)
        .replace(
          "Sieh ihn dir an, bevor du es noch einmal versuchst.",
          "Sehen Sie ihn sich an, bevor Sie es noch einmal versuchen.",
        ),
  },
  books: {
    ...de.books,
    you: "Nur Sie",
    from: (owner, change) =>
      `${owner ? `Von ${owner}` : "Mit Ihnen geteilt"}${change ? "" : ", nur zum Ansehen"}`,
  },
  audience: {
    ...de.audience,
    unknown: "Sie und andere Personen",
    people: (names, others) =>
      de.audience.people(names, others).replace(/^du/, "Sie"),
    you: (what) =>
      `${what === "contact" ? "Diesen Kontakt sehen" : "Diese Kontakte sehen"} in Stube nur Sie. Wer den Server betreibt, kommt an die gespeicherten Daten.`,
    onlyLook: " Ändern können Sie hier nichts.",
    left: (take) => de.audience.left(take).replace("Du kannst", "Sie können"),
  },
  form: {
    ...de.form,
    photoUnreadable:
      "Diese Datei lässt sich nicht als Bild anzeigen. Wählen Sie eine andere aus.",
    noName:
      "Geben Sie einen Namen, eine Firma, eine Nummer oder eine E-Mail-Adresse ein.",
    noDay:
      "Wählen Sie einen Tag und einen Monat, die es gibt. Das Jahr kann leer bleiben oder hat vier Ziffern.",
    entered: "Das hatten Sie eingegeben:",
    idle: "Noch ist nichts geändert. Geben Sie es noch einmal ein und speichern Sie, oder wählen Sie „Abbrechen“, um die neuere Fassung zu behalten.",
    out: "Sie sind abgemeldet. Deshalb lässt sich hier nichts speichern. Was Sie eingegeben haben, bleibt auf dieser Seite. Kopieren Sie, was Sie brauchen. Laden Sie dann die Seite neu und melden Sie sich wieder an.",
    tooOld:
      "Dieser Versuch ist zu lange her, um ihn zu wiederholen, und hat vielleicht geklappt. Sehen Sie in der Liste nach dem Kontakt, bevor Sie noch einmal speichern.",
    full: (book) =>
      `In ${book} ist kein Platz mehr. Löschen Sie dort einen Kontakt, bevor Sie einen neuen hinzufügen.`,
    tooLarge:
      "Dieser Kontakt ist zu groß. Kürzen Sie die Notizen oder entfernen Sie das Foto.",
    changeUnknown: again(de.form.changeUnknown),
    addUnknown: again(de.form.addUnknown),
    failed:
      "Das konnte nicht gespeichert werden. Prüfen Sie Ihre Verbindung und versuchen Sie es noch einmal.",
  },
  deleteContact: {
    ...de.deleteContact,
    you: "Der Kontakt wird in Stube und auf Ihren Handys gelöscht. Nur Sie sehen ihn. Der Kontakt lässt sich 30 Tage lang zurückholen.",
    lost: formal(de.deleteContact.lost),
  },
  move: {
    ...de.move,
    stillYou: "Dort sehen ihn nur Sie, wie jetzt.",
    conflict: (to) =>
      `In ${to} gibt es diesen Kontakt schon, oder ein früherer Versuch läuft noch. Sehen Sie dort nach, bevor Sie es noch einmal versuchen.`,
    full: (to) =>
      `In ${to} ist kein Platz mehr. Löschen Sie dort einen Kontakt, bevor Sie diesen verschieben.`,
    lost: formal(de.move.lost),
  },
  deleteBook: {
    ...de.deleteBook,
    description: (count, shared) =>
      de.deleteBook
        .description(count, shared)
        .replace("deinen Handys", "Ihren Handys")
        .replace("Du kannst es", "Sie können es")
        .replace("siehst nur du es", "sehen nur Sie es"),
    lost: formal(de.deleteBook.lost),
  },
  leave: {
    ...de.leave,
    household: (name, change) =>
      `Damit endet nur die Freigabe mit Ihrem Namen. „${name}“ sehen Sie weiter, weil das Adressbuch mit dem ganzen Haushalt geteilt ist${change ? ". Vielleicht können Sie es dann nicht mehr ändern" : ""}.`,
    people: (name, owner) =>
      `Sie sehen „${name}“ und seine Kontakte nicht mehr, auch nicht auf Ihren Handys. ${owner ? `Nur ${owner}` : "Nur wem es gehört,"} kann es wieder mit Ihnen teilen.`,
    ownerless: (name) =>
      `Sie sehen „${name}“ und seine Kontakte nicht mehr, auch nicht auf Ihren Handys. Es gehört niemandem mehr, der es wieder mit Ihnen teilen könnte.`,
    lost: {
      out: formal(de.leave.lost).out,
      unknown:
        "Der Server hat nicht geantwortet. Deshalb ist nicht klar, ob Sie das Adressbuch verlassen haben. Versuchen Sie es noch einmal: Mehr als einmal geht nicht.",
    },
  },
  takeOver: {
    ...de.takeOver,
    description: (change) =>
      de.takeOver
        .description(change)
        .replace(
          "gehört es dir, und du kannst",
          "gehört es Ihnen, und Sie können",
        ),
    full: de.takeOver.full.replace("Du hast", "Sie haben"),
    lost: {
      out: formal(de.takeOver.lost).out,
      unknown: again(de.takeOver.lost.unknown).replace(
        "dir gehört",
        "Ihnen gehört",
      ),
    },
  },
  naming: {
    ...de.naming,
    aboutNew:
      "Nur Sie sehen dieses Adressbuch und seine Kontakte, bis Sie es teilen. Es erscheint auch auf Ihren verbundenen Handys.",
    tooOld:
      "Dieser Versuch ist zu lange her, um ihn zu wiederholen, und hat vielleicht geklappt. Sehen Sie in Ihren Adressbüchern nach, bevor Sie noch einmal speichern.",
    lostNew: formal(de.naming.lostNew),
    lostRename: formal(de.naming.lostRename),
  },
  deleted: {
    ...de.deleted,
    description:
      "Ein Adressbuch können Sie 30 Tage lang mit allen seinen Kontakten wiederherstellen. Nach dem Wiederherstellen sehen nur Sie es.",
    none: "Sie haben keine gelöschten Adressbücher.",
    signedOut: `Sie sind abgemeldet. ${signIn}`,
    unknown: again(de.deleted.unknown),
  },
  recent: {
    ...de.recent,
    full: (book) =>
      `In ${book} ist kein Platz mehr. Löschen Sie dort einen Kontakt, bevor Sie einen wiederherstellen.`,
    signedOut: `Sie sind abgemeldet. ${signIn}`,
    unknown:
      "Der Server hat nicht geantwortet. Deshalb ist nicht klar, ob der Kontakt wiederhergestellt wurde. Versuchen Sie es noch einmal: Wiederhergestellt wird nur einmal.",
  },
  share: {
    ...de.share,
    about:
      "„Ansehen“ heißt, die Kontakte zu sehen. „Ändern“ heißt auch, sie hinzuzufügen, zu ändern und zu löschen. Nur Sie können das Adressbuch teilen, umbenennen oder löschen.",
  },
  file: {
    ...de.file,
    signedOut: `Sie sind abgemeldet. ${signIn}`,
    denied: "Sie können dieses Adressbuch nicht mehr öffnen.",
    app: "Versuchen Sie es noch einmal, aktualisieren Sie die App oder speichern Sie es im Web in Kontakte.",
    connection: "Prüfen Sie Ihre Verbindung und versuchen Sie es noch einmal.",
  },
  import: {
    ...de.import,
    about:
      "Wählen Sie eine Kontaktdatei (.vcf) aus, die Sie in Ihrer anderen Kontakte-App gespeichert haben. Bevor etwas hinzugefügt wird, sehen Sie, was passiert.",
    signedOut: `Sie sind abgemeldet. Deshalb lässt sich hier nichts importieren. ${signIn}`,
    checkFailed:
      "Die Datei konnte nicht geprüft werden. Es wurde nichts hinzugefügt. Prüfen Sie Ihre Verbindung und versuchen Sie es noch einmal.",
    unreadable:
      "Diese Datei konnte nicht gelesen werden. Wählen Sie sie noch einmal aus.",
    unknown: again(de.import.unknown),
    failed: again(de.import.failed),
    refusals: (book) => ({
      ...de.import.refusals(book),
      400: "Das ist keine Kontaktdatei, oder sie ist nicht vollständig angekommen. Wählen Sie eine Datei aus, die auf .vcf endet.",
      413: "Diese Datei ist zu groß. Stube liest höchstens 64 MiB und 10.000 Kontakte auf einmal. Speichern Sie Ihre Kontakte in kleineren Teilen und importieren Sie sie einzeln.",
      429: "Auf dem Server laufen gerade andere Importe. Warten Sie einen Moment und versuchen Sie es noch einmal.",
    }),
  },
};
