/** Uploading in German, in the words of the phone app where it has them: "du", then "Sie". */
import type { UploadTexts } from "./upload-en.ts";

function words(polite: boolean): UploadTexts {
  const say = (informal: string, formal: string): string =>
    polite ? formal : informal;
  /** As the phone app words asking the household's admin. */
  const ask = say(
    "bitte einen Admin des Haushalts",
    "bitten Sie einen Admin des Haushalts",
  );
  const Ask = say(
    "Bitte einen Admin des Haushalts",
    "Bitten Sie einen Admin des Haushalts",
  );
  return {
    sharedHome: `Andere können ${say("deinen", "Ihren")} eigenen Bereich sehen, deshalb sehen sie auch diese Uploads.`,
    anyway: "Trotzdem hochladen",
    cancel: "Uploads abbrechen",
    held: `Wartet auf ${say("deine", "Ihre")} Entscheidung`,
    adding: "Wird zum Album hinzugefügt",
    uploading: (count) =>
      count === 1
        ? "1 Foto wird hochgeladen"
        : `${String(count)} Fotos werden hochgeladen`,
    notes: {
      unsupported: "Die App „Fotos“ kann diese Datei nicht anzeigen",
      empty: "Diese Datei ist leer",
      unknown: `Der Ablageort ließ sich nicht prüfen. ${say("Versuche", "Versuchen Sie")} es noch einmal.`,
      switched: say(
        "Du hast zu einem anderen Konto oder Haushalt gewechselt. Lade die Seite neu und wähle die Dateien noch einmal.",
        "Sie haben zu einem anderen Konto oder Haushalt gewechselt. Laden Sie die Seite neu und wählen Sie die Dateien noch einmal.",
      ),
      noHome: `${say("Du hast", "Sie haben")} keinen eigenen Bereich zum Hochladen`,
      noFolder: `Für ${say("deine", "Ihre")} Uploads ließ sich kein privater Ordner anlegen`,
      known: `Schon in ${say("deiner", "Ihrer")} Mediathek`,
      cancelledSaved: `In ${say("deiner", "Ihrer")} Mediathek, nicht im Album`,
      lost: "Die Verbindung wurde unterbrochen",
      tooLarge: "Zu groß",
      late: "Hochgeladen, noch nicht im Album",
      forbidden: `Hochgeladen, aber zu diesem Album ${say("kannst du", "können Sie")} nichts hinzufügen`,
      notAdded: "Hochgeladen, aber nicht ins Album aufgenommen",
      fullAccount: `${say("Dein", "Ihr")} Speicher ist voll. ${say("Lösche", "Löschen Sie")} Dateien endgültig oder ${ask} um mehr Platz.`,
      fullHousehold: `Der Speicher dieses Haushalts ist voll. ${Ask} um mehr Platz.`,
      fullInstance: `Auf dem Server ist kein Platz mehr. ${say("Bitte", "Bitten Sie")} die Person, die ihn betreibt, Platz zu schaffen.`,
      full: `Für diesen Upload ist kein Platz mehr. ${Ask} um Hilfe.`,
    },
  };
}

export const uploadDe: UploadTexts = words(false);
export const uploadDeFormal: UploadTexts = words(true);
