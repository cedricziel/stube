/**
 * The module-relative forms of the canonical routes the Photos client surface publishes:
 * `/asset/{id}` and `/album/{id}`. The shell adds `/app/photos`; the id is the whole global id as
 * one path segment.
 */

/** The screens that a narrow window reaches by its tabs. */
export type Section = "timeline" | "albums" | "map" | "people";

const UUID = "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";
const ASSET_ID = new RegExp(`^stube:photos:asset:${UUID}$`);

/** The module-relative path of the canonical single-asset route. */
export const ASSET_PATH = "/asset";

/** The module-relative path of the canonical single-album route. */
export const ALBUM_PATH = "/album";

/**
 * The global id in the one segment after `base`, read once. `null` when `path` is not under `base`;
 * `undefined` for an empty or extra segment, an encoded slash, a malformed escape, or an id that
 * is not `pattern`'s. It never throws.
 */
export function idUnder(
  path: string,
  base: string,
  pattern: RegExp,
): string | null | undefined {
  if (path !== base && !path.startsWith(`${base}/`)) return null;
  const rest = path.slice(base.length + 1);
  const segments = (rest.endsWith("/") ? rest.slice(0, -1) : rest).split("/");
  if (segments.length !== 1) return undefined;
  try {
    const id = decodeURIComponent(segments[0] ?? "");
    return pattern.test(id) ? id : undefined;
  } catch {
    return undefined;
  }
}

export type AssetRoute =
  | { readonly kind: "detail"; readonly id: string }
  | { readonly kind: "unavailable" };

/** What a module-relative path asks of the single-asset route; `null` when it is not under `/asset`. */
export function parseAssetRoute(path: string): AssetRoute | null {
  const id = idUnder(path, ASSET_PATH, ASSET_ID);
  if (id === null) return null;
  return id === undefined ? { kind: "unavailable" } : { kind: "detail", id };
}

/** The module-relative route of the Map screen. */
export const MAP_PATH = "/map";

const AREA_PATH = "/map/area";
const NUMBER = "-?\\d+(?:\\.\\d+)?";
const AREA = new RegExp(`^${NUMBER}(?:,${NUMBER}){3}$`);

/** The route of the photos taken in an area: `west,south,east,north`. */
export const areaPath = (area: string): string =>
  `${AREA_PATH}/${encodeURIComponent(area)}`;

/** The area whose photos `path` shows; `null` for every other path, `undefined` for no area. */
export const parseAreaRoute = (path: string): string | null | undefined =>
  idUnder(path, AREA_PATH, AREA);

/** Whether `path` is the map or the photos of one of its areas. */
export const isMapRoute = (path: string): boolean =>
  path === MAP_PATH || parseAreaRoute(path) !== null;

/** The module-relative route of the People screen. */
export const PEOPLE_PATH = "/people";

const PERSON_PATH = "/person";
const PERSON_ID =
  /^stube:photos:person:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

export const personPath = (id: string): string =>
  `${PERSON_PATH}/${encodeURIComponent(id)}`;

/** The person whose photos `path` shows; `null` for every other path, `undefined` for no person's id. */
export const parsePersonRoute = (path: string): string | null | undefined =>
  idUnder(path, PERSON_PATH, PERSON_ID);
