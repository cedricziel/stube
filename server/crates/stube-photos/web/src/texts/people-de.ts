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
  name: {
    ...peopleDe.name,
    missing: "Geben Sie einen Namen ein",
    unusable: "Dieser Name geht nicht. Versuchen Sie einen anderen.",
    changed: "Diese Person wurde inzwischen geändert. Prüfen Sie den Namen und speichern Sie noch einmal.",
    failed: "Der Name konnte nicht gespeichert werden. Versuchen Sie es noch einmal.",
  },
};
