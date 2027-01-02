/** Links in German, in the words of the phone app: "du", then where "Sie" differs. */
import type { LinksTexts } from "./links-en.ts";

function words(polite: boolean): LinksTexts {
  const say = (informal: string, formal: string): string =>
    polite ? formal : informal;
  return {
    loading: "Links werden geladen",
    none: "Keine geteilten Links",
    noneMeaning: `Links, die ${say("du", "Sie")} zu einem Foto ${say("erstellst", "erstellen")}, stehen hier.`,
    list: "Geteilte Links",
    expires: (date, password) =>
      `Gültig bis ${date}${password ? " · Passwort" : ""}`,
    endOf: (title) => `Link beenden: ${title}`,
    end: "Link beenden",
    ended: "Link beendet",
    notEnded: "Der Link konnte nicht beendet werden.",
    notLoaded: "Die Links konnten nicht geladen werden",
    checking: "Foto wird geprüft",
    gives:
      "Wer den Link hat, kann eine kleinere Kopie ohne Standort- und Kameradaten ansehen und herunterladen.",
    noMotion: "Die Bewegung ist nicht enthalten.",
    pending:
      "Ein Link kann erstellt werden, sobald die Vorschau dieses Fotos fertig ist.",
    unshowable:
      "Dieses Foto kann nicht angezeigt werden und lässt sich deshalb nicht per Link teilen.",
    forbidden: `${say("Du darfst", "Sie dürfen")} dieses Foto nicht per Link teilen.`,
    unchecked: `Das Foto konnte nicht geprüft werden. ${say("Schließe", "Schließen Sie")} diesen Dialog und ${say("versuche", "versuchen Sie")} es noch einmal.`,
    close: "Schließen",
  };
}

export const linksDe: LinksTexts = words(false);
export const linksDeFormal: LinksTexts = words(true);
