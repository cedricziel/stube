import type { TrashTexts } from "./trash-en.ts";

const items = (count: number): string =>
  count === 1 ? "1 Element" : `${String(count)} Elemente`;
/** One item by its name, or how many. */
const what = (name: string | undefined, count: number): string =>
  count === 1 && name !== undefined ? `„${name}“` : items(count);
const is = (count: number): string => (count === 1 ? "ist" : "sind");

/** Restoring from the trash in German; `trash-de-formal.ts` has what differs. */
export const trash: TrashTexts = {
  restore: "Wiederherstellen",
  checking: "Wird geprüft …",
  selection: "Auswahl im Papierkorb",
  unchecked: (one) =>
    `Es konnte nicht geprüft werden, ob du ${one ? "dieses Element" : "diese Elemente"} wiederherstellen kannst.`,
  denied: (total, denied) =>
    denied < total
      ? "Einige der ausgewählten Elemente lassen sich nicht wiederherstellen."
      : `Du kannst ${total === 1 ? "dieses Element" : "diese Elemente"} nicht wiederherstellen.`,
  restored: (name, as, where) =>
    `„${name}“ ist ${as === undefined ? "" : `als „${as}“ `}${
      where === null
        ? ""
        : where === "previous"
          ? "im vorherigen Ordner "
          : "im Hauptordner statt im vorherigen Ordner "
    }wiederhergestellt.`,
  allRestored: (count) => `${items(count)} ${is(count)} wiederhergestellt.`,
  restoredBack: (count) =>
    `${items(count)} ${is(count)} ${count === 1 ? "im vorherigen Ordner" : "in den vorherigen Ordnern"} wiederhergestellt.`,
  moreRestored: (count) =>
    count === 1
      ? "1 weiteres Ergebnis steht hier nicht."
      : `${String(count)} weitere Ergebnisse stehen hier nicht.`,
  moreFailed: (count) =>
    count === 1
      ? "1 weiterer Fehler steht hier nicht."
      : `${String(count)} weitere Fehler stehen hier nicht.`,
  failed: (name, count, why) =>
    `${what(name, count)} ${count === 1 ? "konnte" : "konnten"} nicht wiederhergestellt werden. ${why}`,
  why: {
    noAnswer: "Prüfe die Verbindung und versuche es noch einmal.",
    readOnly: "Der Zielordner lässt sich nicht ändern.",
    forbidden: "Dir fehlt die Berechtigung dafür.",
    other: (said) => `Der Server meldet: „${said}“`,
  },
  gone: (name, count) =>
    `${what(name, count)} ${is(count)} nicht mehr im Papierkorb.`,
  skipped: (name, count) =>
    `${what(name, count)} ${is(count)} nicht wiederhergestellt, weil der Ordner darüber nicht wiederhergestellt werden konnte.`,
};
