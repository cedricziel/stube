/** The phones' backups in German: "du", then where "Sie" differs. The phone app says "Sicherung". */
import type { PhonesTexts } from "./phones-en.ts";

const phones = (count: number): string => (count === 1 ? "Handy" : "Handys");

function words(polite: boolean): PhonesTexts {
  const say = (informal: string, formal: string): string =>
    polite ? formal : informal;
  return {
    locale: "de",
    title: "Handy-Sicherungen",
    checkFailed: "Die Handy-Sicherungen konnten nicht geprüft werden",
    upToDate: (count) =>
      `${String(count)} ${phones(count)} ${count === 1 ? "ist" : "sind"} auf dem neuesten Stand`,
    behind: (behind, count) =>
      count === 1
        ? "Bei 1 Handy bitte nachsehen"
        : `Bei ${String(behind)} von ${String(count)} Handys bitte nachsehen`,
    checking: "Handy-Sicherungen werden geprüft",
    none: "Noch keine Berichte von Handys",
    noneMeaning: say(
      "Öffne in Stube Photos auf deinem Handy „Sicherung“ und tippe auf „Jetzt sichern“.",
      "Öffnen Sie in Stube Photos auf Ihrem Handy „Sicherung“ und tippen Sie auf „Jetzt sichern“.",
    ),
    phone: (id, when) => `Handy ${id} · ${when}`,
    interrupted: "Die letzte Prüfung endete vorzeitig.",
    never: "Noch nie vollständig geprüft.",
    stale: (when) =>
      `Seit 24 Stunden nicht vollständig geprüft. Zuletzt geprüft: ${when}.`,
    completed: (when) => `Zuletzt geprüft: ${when}.`,
    counts: (done, failed, queued, skipped, unread) =>
      `${String(done)} gesichert · ${String(failed)} fehlgeschlagen · ${String(queued)} ${queued === 1 ? "wartet" : "warten"} · ${String(skipped)} übersprungen · ${String(unread)} in geteilten Alben nicht lesbar`,
    explain: `Gezählt wird nur, was die Sicherung umfasst und lesen darf. Um fehlende Objekte anzusehen oder es noch einmal zu versuchen, ${say("öffne", "öffnen Sie")} „Sicherung“ auf dem jeweiligen Handy.`,
    refresh: "Neu laden",
    close: "Schließen",
  };
}

export const phonesDe: PhonesTexts = words(false);
export const phonesDeFormal: PhonesTexts = words(true);
