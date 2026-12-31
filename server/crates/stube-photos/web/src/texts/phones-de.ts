/** The phones' backups in German: "du", then where "Sie" differs. The phone app says "Sicherung". */
import type { PhonesTexts } from "./phones-en.ts";

const phones = (count: number): string => (count === 1 ? "Handy" : "Handys");

function words(polite: boolean): PhonesTexts {
  const say = (informal: string, formal: string): string => (polite ? formal : informal);
  return {
    locale: "de",
    title: "Handy-Sicherungen",
    checkFailed: "Die Handy-Sicherungen konnten nicht geprüft werden",
    upToDate: (count) =>
      `${String(count)} ${phones(count)} ${count === 1 ? "ist" : "sind"} auf dem neuesten Stand`,
    behind: (behind, count) =>
      `${String(behind)} von ${String(count)} ${count === 1 ? "Handy" : "Handys"} ${behind === 1 ? "braucht" : "brauchen"} einen Blick`,
    checking: "Handy-Sicherungen werden geprüft",
    none: "Noch keine Meldung von einem Handy",
    noneMeaning: say(
      "Öffne auf deinem Handy in Stube Photos die Sicherung und tippe auf „Jetzt sichern“.",
      "Öffnen Sie auf Ihrem Handy in Stube Photos die Sicherung und tippen Sie auf „Jetzt sichern“.",
    ),
    phone: (id, when) => `Handy ${id} · ${when}`,
    interrupted: "Suche unterbrochen.",
    never: "Noch keine Suche abgeschlossen.",
    stale: (when) => `Seit 24 Stunden keine Suche abgeschlossen. Zuletzt abgeschlossen: ${when}.`,
    completed: (when) => `Suche abgeschlossen: ${when}.`,
    counts: (done, failed, queued, skipped, unread) =>
      `${String(done)} gesichert · ${String(failed)} fehlgeschlagen · ${String(queued)} ${queued === 1 ? "wartet" : "warten"} · ${String(skipped)} übersprungen · ${String(unread)} ungelesen in geteilten Alben`,
    explain: `Es zählen nur ausgewählte, zugängliche Fotos und Videos. Um Fehlendes zu prüfen oder noch einmal zu versuchen, ${say("öffne", "öffnen Sie")} die Sicherung auf dem Handy.`,
    refresh: "Aktualisieren",
    close: "Schließen",
  };
}

export const phonesDe: PhonesTexts = words(false);
export const phonesDeFormal: PhonesTexts = words(true);
