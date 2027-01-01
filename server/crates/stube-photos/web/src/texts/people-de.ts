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
    description:
      "Stube sucht in den Fotos des Haushalts nach Gesichtern. Wen es findet, siehst du hier.",
  },
  off: {
    title: "Die Gesichtserkennung ist aus",
    description:
      "Ein Admin des Haushalts kann sie in System → Suche einschalten. Dann findet Stube die Personen auf euren Fotos.",
  },
  back: "Zurück zu Personen",
  addName: "Namen hinzufügen",
  rename: "Umbenennen",
  more: "Weitere Aktionen",
  hidden: "Ausgeblendet",
  showHidden: "Ausgeblendete Personen zeigen",
  leaveOutHidden: "Ausgeblendete Personen weglassen",
  nobodyHidden: "Niemand ist ausgeblendet",
  allHidden: "Alle Personen sind ausgeblendet",
  close: "Schließen",
  hide: {
    action: "Person ausblenden",
    title: "Diese Person ausblenden?",
    about:
      "Stube lässt sie dann bei Personen für alle im Haushalt weg. Die Fotos bleiben in der Mediathek. Mit „Ausgeblendete Personen zeigen“ bei Personen findet man sie wieder.",
    confirm: "Ausblenden",
    done: "Die Person ist ausgeblendet",
  },
  show: {
    action: "Wieder bei Personen zeigen",
    title: "Diese Person wieder zeigen?",
    about:
      "Dann steht sie wieder bei Personen, für alle im Haushalt, die ein Foto von ihr sehen.",
    confirm: "Wieder zeigen",
    done: "Die Person steht wieder bei Personen",
  },
  notThem: {
    title: (photos) =>
      photos === 1
        ? "Ist das jemand anderes?"
        : `Zeigen diese ${String(photos)} Fotos jemand anderen?`,
    about: (photos) =>
      photos === 1
        ? "Stube nimmt dieses Foto für alle im Haushalt von der Seite und ordnet es dieser Person nicht wieder zu. In der Mediathek bleibt es."
        : "Stube nimmt diese Fotos für alle im Haushalt von der Seite und ordnet sie dieser Person nicht wieder zu. In der Mediathek bleiben sie.",
    confirm: "Von dieser Seite nehmen",
    again: "Noch einmal versuchen",
    cancel: "Abbrechen",
    done: (photos) =>
      photos === 1
        ? "1 Foto gehört nicht mehr zu dieser Person"
        : `${String(photos)} Fotos gehören nicht mehr zu dieser Person`,
    failed: "Das hat nicht geklappt. Versuche es noch einmal.",
  },
  same: {
    action: "Dieselbe Person wie …",
    title: "Wer ist dieselbe Person?",
    about:
      "Wähle jemanden, der dieselbe Person ist. Stube zeigt dann alle Fotos auf einer Seite.",
    nobody: "Es gibt noch niemand anderen.",
    question: "Ist das dieselbe Person?",
    detail: (name, other) => {
      const who = name ?? other;
      const lost =
        name !== null && other !== null && name !== other
          ? ` Der Name ${other} fällt weg.`
          : "";
      return `Alle Fotos stehen dann für alle im Haushalt ${who === null ? "auf einer Seite" : `unter ${who}`}.${lost} Das lässt sich nicht rückgängig machen.`;
    },
    back: "Zurück",
    confirm: "Ja, dieselbe Person",
    gone: "Eine der beiden Personen gibt es hier nicht mehr.",
    failed: "Das hat nicht geklappt. Versuche es noch einmal.",
  },
  faces: {
    heading: "Auf diesem Foto",
    place: (place) => `Wer ist das? Gesicht ${String(place)} von links`,
    without: (faces) =>
      faces === 1
        ? "1 Gesicht hat keinen Namen"
        : `${String(faces)} Gesichter haben keinen Namen`,
    photos: "Fotos zeigen",
    somebodyElse: "Jemand anderes",
    known: "Personen mit Namen",
    everywhere:
      "Den Namen bekommen alle Fotos, die Stube von dieser Person gefunden hat, für alle im Haushalt, die sie sehen.",
    onlyHere:
      "Das ändert nur dieses Gesicht. Wer im Haushalt das Foto sieht, sieht auch den Namen.",
    joins: (name) =>
      `Alle Fotos dieser Person stehen dann für alle im Haushalt unter ${name}. Das lässt sich nicht rückgängig machen.`,
    exists: (name) =>
      `${name} gibt es schon. Wähle die Person unten aus oder speichere noch einmal, um jemand anderen mit diesem Namen hinzuzufügen.`,
    already: (name) =>
      `Dieses Gesicht gehört schon zu ${name}. Speichere noch einmal, um jemand anderen mit diesem Namen hinzuzufügen.`,
    nobody: (name) => `Nicht ${name}, ich weiß nicht, wer`,
    saved: (name) => `Als ${name} gespeichert`,
    taken: (name) => `Steht nicht mehr unter ${name}`,
    gone: "Das hat sich inzwischen geändert. Schließe das Fenster und sieh noch einmal nach.",
    denied: "Du kannst in diesem Haushalt keine Personen ändern.",
    failed: "Das hat nicht geklappt. Versuche es noch einmal.",
  },
  name: {
    label: "Name",
    audience:
      "Den Namen sehen alle im Haushalt, die ein Foto dieser Person sehen.",
    missing: "Gib einen Namen ein",
    long: (most) => `Höchstens ${String(most)} Zeichen`,
    unusable: "Dieser Name geht nicht. Versuche einen anderen.",
    cancel: "Abbrechen",
    save: "Speichern",
    changed: (now) =>
      now === null
        ? "Diese Person wurde inzwischen geändert. Speichere noch einmal, um diesen Namen zu nehmen."
        : `Diese Person wurde inzwischen geändert und heißt jetzt ${now}. Speichere noch einmal, um den Namen zu ersetzen.`,
    gone: "Diese Person gibt es hier nicht mehr.",
    failed:
      "Der Name konnte nicht gespeichert werden. Versuche es noch einmal.",
  },
};

/** The same with "Sie". */
export const peopleDeFormal: PeopleTexts = {
  ...peopleDe,
  none: {
    ...peopleDe.none,
    description:
      "Stube sucht in den Fotos des Haushalts nach Gesichtern. Wen es findet, sehen Sie hier.",
  },
  off: {
    ...peopleDe.off,
    description:
      "Ein Admin des Haushalts kann sie in System → Suche einschalten. Dann findet Stube die Personen auf Ihren Fotos.",
  },
  notThem: {
    ...peopleDe.notThem,
    failed: "Das hat nicht geklappt. Versuchen Sie es noch einmal.",
  },
  same: {
    ...peopleDe.same,
    about:
      "Wählen Sie jemanden, der dieselbe Person ist. Stube zeigt dann alle Fotos auf einer Seite.",
    failed: "Das hat nicht geklappt. Versuchen Sie es noch einmal.",
  },
  faces: {
    ...peopleDe.faces,
    exists: (name) =>
      `${name} gibt es schon. Wählen Sie die Person unten aus oder speichern Sie noch einmal, um jemand anderen mit diesem Namen hinzuzufügen.`,
    already: (name) =>
      `Dieses Gesicht gehört schon zu ${name}. Speichern Sie noch einmal, um jemand anderen mit diesem Namen hinzuzufügen.`,
    gone: "Das hat sich inzwischen geändert. Schließen Sie das Fenster und sehen Sie noch einmal nach.",
    denied: "Sie können in diesem Haushalt keine Personen ändern.",
    failed: "Das hat nicht geklappt. Versuchen Sie es noch einmal.",
  },
  name: {
    ...peopleDe.name,
    missing: "Geben Sie einen Namen ein",
    unusable: "Dieser Name geht nicht. Versuchen Sie einen anderen.",
    changed: (now) =>
      now === null
        ? "Diese Person wurde inzwischen geändert. Speichern Sie noch einmal, um diesen Namen zu nehmen."
        : `Diese Person wurde inzwischen geändert und heißt jetzt ${now}. Speichern Sie noch einmal, um den Namen zu ersetzen.`,
    failed:
      "Der Name konnte nicht gespeichert werden. Versuchen Sie es noch einmal.",
  },
};
