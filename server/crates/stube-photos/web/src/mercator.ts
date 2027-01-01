/** The square world of Web Mercator, and the part of it that a map shows. */

/** A place in the world: 0 to 1 from the 180th meridian east, and from the top down. */
export interface Spot {
  readonly x: number;
  readonly y: number;
}

/** What a map shows: the spot in its middle, and how close it is. One step doubles the scale. */
export interface View extends Spot {
  readonly zoom: number;
}

/** The size of a map on the screen, in CSS pixels. */
export interface Size {
  readonly width: number;
  readonly height: number;
}

/** A box of the world in degrees. One that crosses the 180th meridian has its west east of its east. */
export interface Area {
  readonly west: number;
  readonly south: number;
  readonly east: number;
  readonly north: number;
}

/** How wide the world is at zoom 0. */
const TILE = 256;
/** Closer than this, the coast of the shipped map is no longer where it is in the world. */
export const MAX_ZOOM = 10;
/** The latitude where the square ends. */
const EDGE = 85.0511287798066;
/** What stays free around an area that is zoomed to. */
const MARGIN = 72;

const clamp = (value: number, least: number, most: number): number =>
  Math.min(Math.max(value, least), most);

/** How wide the world is, in pixels. */
export const scaleOf = (zoom: number): number => TILE * 2 ** zoom;

const wrap = (x: number): number => x - Math.floor(x);

export function project(longitude: number, latitude: number): Spot {
  const angle = (clamp(latitude, -EDGE, EDGE) * Math.PI) / 180;
  return {
    x: (longitude + 180) / 360,
    y: 0.5 - Math.log(Math.tan(Math.PI / 4 + angle / 2)) / (2 * Math.PI),
  };
}

/** The latitude at `y`; the map's edges stand for the poles, which it does not reach. */
const latitudeAt = (y: number): number => {
  if (y <= 0) return 90;
  if (y >= 1) return -90;
  return (Math.atan(Math.sinh(Math.PI * (1 - 2 * y))) * 180) / Math.PI;
};

/** Reads `west,south,east,north`; `null` for anything else. */
export function parseArea(text: string): Area | null {
  const sides = text
    .split(",")
    .map((side) => (side.trim() ? Number(side) : NaN));
  const [west, south, east, north] = sides;
  if (sides.length !== 4 || !sides.every(Number.isFinite)) return null;
  return {
    west: west ?? 0,
    south: south ?? 0,
    east: east ?? 0,
    north: north ?? 0,
  };
}

/** The zoom at which the whole world fits the width, so that no place is on the map twice. */
export const leastZoom = (size: Size): number =>
  Math.min(Math.log2(Math.max(size.width, 1) / TILE), MAX_ZOOM);

/** The nearest view that a map of this size can show. */
export function settle(view: View, size: Size): View {
  const zoom = clamp(view.zoom, leastZoom(size), MAX_ZOOM);
  const half = size.height / scaleOf(zoom) / 2;
  return {
    x: wrap(view.x),
    y: half >= 0.5 ? 0.5 : clamp(view.y, half, 1 - half),
    zoom,
  };
}

/** Where a spot is on the screen, in the copy of the world that is nearest to the middle. */
export function onScreen(
  spot: Spot,
  view: View,
  size: Size,
): { readonly left: number; readonly top: number } {
  const scale = scaleOf(view.zoom);
  return {
    left: size.width / 2 + (wrap(spot.x - view.x + 0.5) - 0.5) * scale,
    top: size.height / 2 + (spot.y - view.y) * scale,
  };
}

/** Moves the map by so many pixels, as a hand that drags it does. */
export const moved = (view: View, size: Size, by: Spot): View =>
  settle(
    {
      ...view,
      x: view.x - by.x / scaleOf(view.zoom),
      y: view.y - by.y / scaleOf(view.zoom),
    },
    size,
  );

/** Zooms by so many steps and keeps what is at `at`, in pixels from the middle, where it is. */
export function zoomed(
  view: View,
  size: Size,
  steps: number,
  at: Spot = { x: 0, y: 0 },
): View {
  const zoom = clamp(view.zoom + steps, leastZoom(size), MAX_ZOOM);
  const kept = 1 / scaleOf(view.zoom) - 1 / scaleOf(zoom);
  return settle(
    { x: view.x + at.x * kept, y: view.y + at.y * kept, zoom },
    size,
  );
}

const extent = (area: Area): Size => ({
  width: wrap((area.east - area.west) / 360),
  height: project(0, area.south).y - project(0, area.north).y,
});

/** How many pixels the longer side of the area has at the closest zoom. */
export const closestExtent = (area: Area): number => {
  const { width, height } = extent(area);
  return Math.max(width, height) * scaleOf(MAX_ZOOM);
};

/** The view that shows the whole area as large as it fits. */
export function fitting(area: Area, size: Size): View {
  const { width, height } = extent(area);
  const fits = (share: number, room: number): number =>
    Math.log2(Math.max(room - 2 * MARGIN, TILE / 4) / TILE / share);
  return settle(
    {
      x: project(area.west, 0).x + width / 2,
      y: project(0, area.north).y + height / 2,
      zoom: Math.min(fits(width, size.width), fits(height, size.height)),
    },
    size,
  );
}

/** What to ask the server for, to show clusters in a view. */
export interface Question {
  readonly bbox: string;
  readonly zoom: number;
}

/**
 * The clusters to ask for. The server groups photos by a grid of `2^(zoom + 2)` cells along the
 * world; the cells asked for are 1.2 to 2.4 pictures wide. The box ends where cells end: a cell
 * that is only partly in it would count only some of its photos.
 */
export function question(view: View, size: Size): Question {
  const zoom = Math.max(0, Math.round(view.zoom - 0.75));
  const cells = 2 ** (zoom + 2);
  const scale = scaleOf(view.zoom);
  const first = (middle: number, room: number): number =>
    Math.floor((middle - room / scale / 2) * cells) / cells;
  const last = (middle: number, room: number): number =>
    Math.ceil((middle + room / scale / 2) * cells) / cells;
  const left = first(view.x, size.width);
  const right = last(view.x, size.width);
  const whole = right - left >= 1;
  const degrees = (x: number): number => x * 360 - 180;
  const sides = [
    whole ? -180 : degrees(wrap(left)),
    latitudeAt(last(view.y, size.height)),
    whole ? 180 : degrees(wrap(right) || 1),
    latitudeAt(first(view.y, size.height)),
  ];
  return { bbox: sides.map((side) => +side.toFixed(7)).join(","), zoom };
}
