/** The Map screen and one area's page in German. */
import type { MapTexts } from "./map-en.ts";

export const mapDe: MapTexts = {
  title: "Karte",
  loading: "Karte wird geladen",
  failed: "Die Karte konnte nicht geladen werden",
  map: "Karte deiner Fotos",
  keys: "Verschiebe die Karte mit den Pfeiltasten und zoome mit Plus und Minus.",
  zoomIn: "Vergrößern",
  zoomOut: "Verkleinern",
  world: "Ganze Welt zeigen",
  somewhere: "Verschiedene Orte",
  cluster: (place, count, shown) =>
    `${place}, ${count === 1 ? "1 Foto" : `${shown} Fotos`}`,
  stale: "Die Fotos hier konnten nicht geladen werden.",
  again: "Noch einmal versuchen",
  none: {
    title: "Noch kein Foto hat einen Ort",
    description:
      "Hier erscheinen Fotos, die ihren Aufnahmeort enthalten. Kameras und Handys speichern ihn nur, wenn der Standort eingeschaltet ist.",
  },
  credit: "GeoNames, Natural Earth",
  back: "Zurück zur Karte",
  area: "Fotos auf der Karte",
};

/** German with "Sie". */
export const mapDeFormal: MapTexts = {
  ...mapDe,
  map: "Karte Ihrer Fotos",
  keys: "Verschieben Sie die Karte mit den Pfeiltasten und zoomen Sie mit Plus und Minus.",
};
