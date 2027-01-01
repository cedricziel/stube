/** The texts of the Map screen and of one area's page, fetched with them. */
import { photosTexts } from "./index.ts";

export const mapEn = {
  title: "Map",
  loading: "Loading the map",
  failed: "The map could not be loaded",
  /** The map itself, for a screen reader. */
  map: "Map of your photos",
  keys: "Move the map with the arrow keys, and zoom with plus and minus.",
  zoomIn: "Zoom in",
  zoomOut: "Zoom out",
  world: "Show the whole world",
  /** Photos without a place that all of them share. */
  somewhere: "Different places",
  cluster: (place: string, count: number, shown: string): string =>
    `${place}, ${count === 1 ? "1 photo" : `${shown} photos`}`,
  stale: "The photos here could not be loaded.",
  again: "Try again",
  none: {
    title: "No photo has a place yet",
    description:
      "Photos appear here when they say where they were taken. Cameras and phones save that only with the location turned on.",
  },
  /** Whose data the map is. */
  credit: "GeoNames, Natural Earth",
  back: "Back to the map",
  /** Above the photos of an area, while its name is not known. */
  area: "Photos on the map",
};

export type MapTexts = typeof mapEn;

/** These texts for the window a component is in; call it while the component is set up. */
export const mapTexts = (): MapTexts => photosTexts().map ?? mapEn;
