/** The People screen and one person's page in German. */
import type { PeopleTexts } from "./people-en.ts";

export const peopleDe: PeopleTexts = {
  title: "Personen",
  loading: "Personen werden geladen",
  failed: "Die Personen konnten nicht geladen werden",
  moreFailed: "Weitere Personen konnten nicht geladen werden.",
  unnamed: "Wer ist das?",
  person: "Person",
  none: {
    title: "Noch keine Personen",
    description: "Stube sucht in den Fotos des Haushalts nach Gesichtern. Wen es findet, siehst du hier.",
  },
  off: {
    title: "Die Gesichtserkennung ist aus",
    description: "Ein Admin des Haushalts kann sie in System → Suche einschalten. Dann findet Stube die Personen auf euren Fotos.",
  },
  back: "Zurück zu Personen",
  addName: "Name hinzufügen",
  rename: "Umbenennen",
  more: "Weitere Aktionen",
  notThem: {
    title: (photos) => (photos === 1 ? "Ist das jemand anderes?" : `Zeigen diese ${String(photos)} Fotos jemand anderen?`),
    about: (photos) =>
      photos === 1
        ? "Stube nimmt dieses Foto für alle im Haushalt von der Seite und ordnet es dieser Person nicht wieder zu. In der Mediathek bleibt es."
        : "Stube nimmt diese Fotos für alle im Haushalt von der Seite und ordnet sie dieser Person nicht wieder zu. In der Mediathek bleiben sie.",
    confirm: "Von dieser Seite nehmen",
    again: "Noch einmal versuchen",
    cancel: "Abbrechen",
    done: (photos) => (photos === 1 ? "1 Foto ist nicht mehr auf dieser Seite" : `${String(photos)} Fotos sind nicht mehr auf dieser Seite`),
    failed: "Das hat nicht geklappt. Versuche es noch einmal.",
  },
  same: {
    action: "Dieselbe Person wie …",
    title: "Wer ist dieselbe Person?",
    about: "Wähle jemanden, der dieselbe Person ist. Stube zeigt dann alle Fotos auf einer Seite.",
    nobody: "Es gibt noch niemand anderen.",
    question: "Ist das dieselbe Person?",
    detail: (name, other) => {
      const who = name ?? other;
      const lost = name !== null && other !== null && name !== other ? ` Der Name ${other} fällt weg.` : "";
      return `Alle Fotos stehen dann für alle im Haushalt ${who === null ? "auf einer Seite" : `unter ${who}`}.${lost} Das lässt sich nicht rückgängig machen.`;
    },
    back: "Zurück",
    confirm: "Zusammenführen",
    gone: "Eine der beiden Personen gibt es hier nicht mehr.",
    failed: "Das hat nicht geklappt. Versuche es noch einmal.",
  },
  name: {
    label: "Name",
    audience: "Den Namen sehen alle im Haushalt, die ein Foto dieser Person sehen.",
    missing: "Gib einen Namen ein",
    long: (most) => `Höchstens ${String(most)} Zeichen`,
    unusable: "Dieser Name geht nicht. Versuche einen anderen.",
    cancel: "Abbrechen",
    save: "Speichern",
    changed: "Diese Person wurde inzwischen geändert. Prüfe den Namen und speichere noch einmal.",
    gone: "Diese Person gibt es hier nicht mehr.",
    failed: "Der Name konnte nicht gespeichert werden. Versuche es noch einmal.",
  },
};

/** The same with "Sie". */
export const peopleDeFormal: PeopleTexts = {
  ...peopleDe,
  none: {
    ...peopleDe.none,
    description: "Stube sucht in den Fotos des Haushalts nach Gesichtern. Wen es findet, sehen Sie hier.",
  },
  off: {
    ...peopleDe.off,
    description: "Ein Admin des Haushalts kann sie in System → Suche einschalten. Dann findet Stube die Personen auf Ihren Fotos.",
  },
  notThem: { ...peopleDe.notThem, failed: "Das hat nicht geklappt. Versuchen Sie es noch einmal." },
  same: {
    ...peopleDe.same,
    about: "Wählen Sie jemanden, der dieselbe Person ist. Stube zeigt dann alle Fotos auf einer Seite.",
    failed: "Das hat nicht geklappt. Versuchen Sie es noch einmal.",
  },
  name: {
    ...peopleDe.name,
    missing: "Geben Sie einen Namen ein",
    unusable: "Dieser Name geht nicht. Versuchen Sie einen anderen.",
    changed: "Diese Person wurde inzwischen geändert. Prüfen Sie den Namen und speichern Sie noch einmal.",
    failed: "Der Name konnte nicht gespeichert werden. Versuchen Sie es noch einmal.",
  },
};
