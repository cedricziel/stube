/** The import dialog in German: "du", then where "Sie" differs. */
import type { ImportTexts } from "./import-en.ts";

const number = new Intl.NumberFormat("de");
const things = (count: number, one: string, many: string): string =>
  `${number.format(count)} ${count === 1 ? one : many}`;
const items = (count: number): string => things(count, "Objekt", "Objekte");
const files = (count: number): string => things(count, "Datei", "Dateien");
const details = (count: number): string => things(count, "Beschreibung", "Beschreibungen");
const will = (count: number): string => (count === 1 ? "wird" : "werden");

function words(polite: boolean): ImportTexts {
  const say = (informal: string, formal: string): string => (polite ? formal : informal);
  const you = say("du", "Sie");
  const yourLibrary = say("deine alte Mediathek", "Ihre alte Mediathek");
  const keep = say("Behalte", "Behalten Sie");
  return {
    locale: "de",
    title: "Exportierte Mediathek importieren",
    folder: "Exportordner",
    zips: "ZIP-Dateien des Exports",
    intro: `${say("Wähle", "Wählen Sie")} die Mediathek, die ${you} heruntergeladen ${say("hast", "haben")}: den entpackten Ordner oder alle ZIP-Dateien zusammen. Aufnahmedaten, Orte, Bildunterschriften und Alben kommen mit.`,
    private: `Die Mediathek wird auf diesem Computer gelesen. Gespeichert wird in Stube erst, wenn ${you} ${say("bestätigst", "bestätigen")}.`,
    reading: "Export wird gelesen",
    checking: "Es wird geprüft, was schon in Stube ist",
    importing: "Wird importiert",
    filling: "Warten auf Fotos, Alben werden gefüllt",
    progress: (done, total) => `${number.format(done)} von ${number.format(total)}`,
    keepOpen: `${say("Du kannst", "Sie können")} diesen Dialog schließen. ${say("Lass", "Lassen Sie")} den Browser-Tab offen, bis der Import fertig ist.`,
    found: {
      photos: "Fotos",
      videos: "Videos",
      albums: "Alben",
      fresh: "Neu",
      known: "Schon in Stube",
      copies: "Gleiche Kopien",
    },
    andMore: (names, more) => `${names} und ${number.format(more)} weitere`,
    albumList: (count) => `Alben (${number.format(count)})`,
    albumHolds: items,
    addedToYours: `kommt in ${say("dein", "Ihr")} Album mit diesem Namen`,
    unreadable: (names, count) =>
      `${names} ${count === 1 ? "konnte" : "konnten"} nicht gelesen werden, deshalb ist der Import nicht vollständig. ${say("Lade", "Laden Sie")} ${count === 1 ? "die Datei" : "die Dateien"} noch einmal als ZIP herunter und ${say("wähle", "wählen Sie")} dann alle Teile zusammen. ${keep} bis dahin ${yourLibrary}.`,
    absent: (names, count) =>
      `${names} ${count === 1 ? "fehlt" : "fehlen"} in dieser Auswahl. ${keep} ${yourLibrary}, bis alle Teile importiert sind.`,
    refused: (count, finished) =>
      `${files(count)} ${finished ? (count === 1 ? "wurde nicht" : "wurden nicht") : count === 1 ? "kann nicht" : "können nicht"} importiert${finished ? "" : " werden"}. Die Namen stehen unter „Zu prüfen“.`,
    broken: (count) =>
      `${details(count)} in dieser Auswahl ${count === 1 ? "konnte" : "konnten"} nicht gelesen werden. Aufnahmedaten, Orte, Bildunterschriften oder ein Albumtitel können fehlen. ${keep} ${yourLibrary} oder ${say("sieh", "sehen Sie")} die Dateien unter „Zu prüfen“ nach.`,
    undetailed: (count) =>
      `${items(count)}, ${count === 1 ? "das" : "die"} schon in Stube ${count === 1 ? "ist, hat" : "sind, haben"} die Angaben aus dem Export nicht. Die Gründe stehen unter „Zu prüfen“.`,
    orphans: (count) =>
      `${details(count)} in dieser Auswahl ${count === 1 ? "passt" : "passen"} sicher zu keinem Bild. Ein Teil kann fehlen, oder der Export hat einen langen Namen gekürzt. Die Namen stehen unter „Zu prüfen“.`,
    attention: (count) => `Zu prüfen (${number.format(count)})`,
    more: (count) => `${things(count, "weiteres Objekt", "weitere Objekte")} im Protokoll.`,
    unfinished: "Einige Objekte sind noch nicht fertig.",
    incomplete: "Der Import ist beendet, aber nicht vollständig.",
    look: `Alles ist fertig. ${say("Sieh", "Sehen Sie")} nach, was zu prüfen ist.`,
    done: "Alles ist fertig.",
    receiptPartly: "Das Protokoll führt nur auf, was gelesen werden konnte.",
    receiptAll: (count) =>
      count === 1
        ? "Das Protokoll erfasst die Datei in dieser Auswahl."
        : `Das Protokoll erfasst alle ${files(count)} in dieser Auswahl.`,
    stopped: "Der Import wurde angehalten. Importiertes bleibt.",
    continueHint: say(
      "Mache jetzt weiter oder wähle denselben Export später noch einmal.",
      "Machen Sie jetzt weiter oder wählen Sie denselben Export später noch einmal.",
    ),
    allThere: (leftOut) =>
      `${leftOut ? "Alles, was nicht ausgelassen wird," : "Alles aus dieser Auswahl"} ist schon in Stube.`,
    onlyYou: `Nur ${you} ${say("kannst", "können")} die importierten Fotos und Alben sehen. Freigaben werden nicht übernommen.`,
    trash: (count) => `${items(count)} aus dem Papierkorb ${will(count)} ausgelassen.`,
    archived: (count) =>
      `${things(count, "archiviertes Objekt", "archivierte Objekte")} ${will(count)} wie die anderen importiert.`,
    others: (count) =>
      `${items(count)} eines Typs, den Fotos nicht anzeigen kann, ${will(count)} in Dateien aufbewahrt.`,
    leftOut: (count) => `${things(count, "andere Datei", "andere Dateien")} ${will(count)} ausgelassen.`,
    shared: (count) =>
      `${items(count)}, ${count === 1 ? "das" : "die"} ${you} in Stube ${say("siehst", "sehen")}, ${count === 1 ? "liegt" : "liegen"} nicht in ${say("deinem", "Ihrem")} eigenen Bereich, zum Beispiel weil andere ${count === 1 ? "es" : "sie"} mit ${say("dir", "Ihnen")} teilen oder ${count === 1 ? "es" : "sie"} auf einem externen Laufwerk ${count === 1 ? "liegt" : "liegen"}. ${say("Du bekommst deine", "Sie bekommen Ihre")} eigene Kopie.`,
    joins: (count) =>
      `${things(count, "Album", "Alben")} ${will(count)} zu ${count === 1 ? "einem gleichnamigen Album" : "gleichnamigen Alben"} hinzugefügt, ${count === 1 ? "das" : "die"} ${you} schon ${say("hast", "haben")}.`,
    detailing: (count) =>
      `${items(count)}, ${count === 1 ? "das" : "die"} schon in Stube ${count === 1 ? "ist, bekommt" : "sind, bekommen"} eine Datei mit den Angaben aus dem Export. Fotos nutzt sie nur für das, was fehlt.`,
    known: "Fotos, die schon in Stube sind, werden nicht noch einmal gesendet oder ersetzt. In ihre Alben kommen sie trotzdem.",
    stop: "Anhalten",
    close: "Schließen",
    chooseZips: "ZIP-Dateien wählen",
    chooseFolder: "Ordner wählen",
    tryAgain: "Noch einmal versuchen",
    another: "Anderen Export wählen",
    save: "Protokoll speichern",
    continue: "Weitermachen",
    start: (count, size) => `${items(count)} importieren (${size})`,
    addDetails: (count) => `Angaben zu ${things(count, "Objekt", "Objekten")} hinzufügen`,
    fill: "Alben füllen",
    finish: "Fertig",
  };
}

export const importDe: ImportTexts = words(false);
export const importDeFormal: ImportTexts = words(true);
