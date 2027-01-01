import { asset, json } from "./albums-helpers.ts";

/** Photos taken near each other, as `GET /map/clusters` answers them. */
export const cluster = (
  n: number,
  longitude: number,
  latitude: number,
  extra: Record<string, unknown> = {},
) => ({
  longitude,
  latitude,
  count: 1,
  area: [longitude, latitude, longitude, latitude].join(","),
  cover: { id: asset(n), thumb_v: "1" },
  ...extra,
});

export const MUNICH = cluster(1, 11.57, 48.14, {
  count: 1234,
  area: "11.5,48.1,11.6,48.2",
  place: { city: "Munich", region: "Bavaria", country_name: "Germany" },
});
export const ITALY = cluster(2, 12.5, 42, {
  count: 20,
  area: "8,38,17,46",
  place: { country: "IT", country_name: "Italy" },
});
export const SYDNEY = cluster(3, 151.2, -33.87, {
  place: { city: "Sydney", country_name: "Australia" },
});

/** A world of one square island and one town. */
export const island = {
  type: "FeatureCollection",
  features: [
    {
      type: "Feature",
      id: "land",
      properties: {},
      geometry: {
        type: "MultiPolygon",
        coordinates: [
          [
            [
              [-20, -20],
              [20, -20],
              [20, 20],
              [-20, 20],
              [-20, -20],
            ],
          ],
        ],
      },
    },
    {
      type: "Feature",
      id: "places",
      properties: { en: ["Middletown"], de: ["Mittelstadt"], population: [1] },
      geometry: { type: "MultiPoint", coordinates: [[0, 0]] },
    },
  ],
};

export const CLUSTERS = "/api/photos/v1/map/clusters";
/** Answers the map's requests; `clusters` may depend on what is asked. */
export const mapServer =
  (
    clusters: (url: URL) => unknown[] | Response = () => [
      MUNICH,
      ITALY,
      SYDNEY,
    ],
    world: unknown = island,
  ) =>
  (url: URL): Response | undefined => {
    if (url.pathname === "/api/photos/v1/map/basemap")
      return json(world, {
        headers: { "content-type": "application/geo+json" },
      });
    if (url.pathname !== CLUSTERS) return undefined;
    const answer = clusters(url);
    return answer instanceof Response ? answer : json({ clusters: answer });
  };
