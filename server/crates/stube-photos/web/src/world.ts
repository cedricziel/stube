/** The shipped map of the world: read once, and drawn in the colours of the theme. */
import {
  onScreen,
  project,
  scaleOf,
  type Size,
  type Spot,
  type View,
} from "./mercator.ts";

type Position = readonly number[];

/** What the server sends: GeoJSON with one feature each for `land`, `lakes`, `borders` and `places`. */
export interface WorldFile {
  readonly features: readonly {
    readonly id: string;
    readonly properties: Readonly<Record<string, unknown>>;
    readonly geometry: { readonly coordinates: unknown };
  }[];
}

/** An outline, with the box it lies in. */
interface Shape {
  readonly path: Path2D;
  readonly left: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
}

interface Town extends Spot {
  readonly name: string;
  readonly german: string;
}

export interface World {
  readonly land: readonly Shape[];
  readonly lakes: readonly Shape[];
  readonly borders: readonly Shape[];
  /** The biggest first. */
  readonly towns: readonly Town[];
}

function shapeOf(
  lines: readonly (readonly Position[])[],
  closed: boolean,
): Shape {
  const path = new Path2D();
  let [left, top, right, bottom] = [1, 1, 0, 0];
  for (const line of lines) {
    line.forEach(([longitude = 0, latitude = 0], index) => {
      const { x, y } = project(longitude, latitude);
      left = Math.min(left, x);
      right = Math.max(right, x);
      top = Math.min(top, y);
      bottom = Math.max(bottom, y);
      if (index === 0) path.moveTo(x, y);
      else path.lineTo(x, y);
    });
    if (closed) path.closePath();
  }
  return { path, left, top, right, bottom };
}

export function readWorld(file: WorldFile): World {
  const feature = (id: string) =>
    file.features.find((candidate) => candidate.id === id);
  const polygons = (id: string): readonly Shape[] =>
    (
      (feature(id)?.geometry.coordinates ??
        []) as readonly (readonly (readonly Position[])[])[]
    ).map((rings) => shapeOf(rings, true));
  const places = feature("places");
  const names = (key: string) =>
    (places?.properties[key] ?? []) as readonly string[];
  const english = names("en");
  const german = names("de");
  return {
    land: polygons("land"),
    lakes: polygons("lakes"),
    borders: (
      (feature("borders")?.geometry.coordinates ??
        []) as readonly (readonly Position[])[]
    ).map((line) => shapeOf([line], false)),
    towns: ((places?.geometry.coordinates ?? []) as readonly Position[]).map(
      ([longitude = 0, latitude = 0], index) => ({
        ...project(longitude, latitude),
        name: english[index] ?? "",
        german: german[index] ?? "",
      }),
    ),
  };
}

/** A box on the screen. */
export interface Box {
  readonly left: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
}

const touches = (one: Box, other: Box): boolean =>
  one.left < other.right &&
  other.left < one.right &&
  one.top < other.bottom &&
  other.top < one.bottom;

/** How many towns are tried for each step of the zoom: a far view names only the biggest. */
const townsAt = (zoom: number): number => Math.round(12 * 2.1 ** zoom);

export interface Look {
  /** The view and the size of the canvas in CSS pixels, and how many of its own pixels each has. */
  readonly view: View;
  readonly size: Size;
  readonly density: number;
  readonly german: boolean;
  /** Where the clusters are, which no name may run into. */
  readonly taken: readonly Box[];
  readonly colours: {
    readonly sea: string;
    readonly land: string;
    readonly line: string;
    readonly name: string;
  };
  readonly font: string;
}

/** Draws the part of the world that the view shows. */
export function paint(
  context: CanvasRenderingContext2D,
  world: World,
  look: Look,
): void {
  const { view, size, density, colours } = look;
  const scale = scaleOf(view.zoom);
  const half = { x: size.width / scale / 2, y: size.height / scale / 2 };
  const seen = {
    left: view.x - half.x,
    right: view.x + half.x,
    top: view.y - half.y,
    bottom: view.y + half.y,
  };
  context.setTransform(density, 0, 0, density, 0, 0);
  context.fillStyle = colours.sea;
  context.fillRect(0, 0, size.width, size.height);

  // The world goes on past the 180th meridian, so a copy of it may lie on either side.
  for (let copy = Math.floor(seen.left); copy < seen.right; copy += 1) {
    const k = density * scale;
    context.setTransform(k, 0, 0, k, (copy - seen.left) * k, -seen.top * k);
    const here = (shape: Shape): boolean =>
      // Smaller than half a pixel, nobody sees it.
      Math.max(shape.right - shape.left, shape.bottom - shape.top) * scale >
        0.5 &&
      touches(shape, {
        ...seen,
        left: seen.left - copy,
        right: seen.right - copy,
      });
    context.fillStyle = colours.land;
    for (const shape of world.land)
      if (here(shape)) context.fill(shape.path, "evenodd");
    // The map ends before the South Pole, and everything beyond its edge is land.
    if (seen.bottom > 1) context.fillRect(0, 1, 1, seen.bottom - 1);
    context.fillStyle = colours.sea;
    for (const shape of world.lakes)
      if (here(shape)) context.fill(shape.path, "evenodd");
    context.strokeStyle = colours.line;
    context.lineWidth = 1 / scale;
    for (const shape of world.borders)
      if (here(shape)) context.stroke(shape.path);
  }

  context.setTransform(density, 0, 0, density, 0, 0);
  context.font = look.font;
  context.textAlign = "center";
  context.textBaseline = "middle";
  context.lineJoin = "round";
  context.lineWidth = 3;
  context.strokeStyle = colours.land;
  context.fillStyle = colours.name;
  const line = 16;
  const taken: Box[] = [...look.taken];
  for (const town of world.towns.slice(0, townsAt(view.zoom))) {
    const { left, top } = onScreen(town, view, size);
    if (left < 0 || left > size.width || top < 0 || top > size.height) continue;
    const name = (look.german && town.german) || town.name;
    const reach = context.measureText(name).width / 2 + 6;
    const box = {
      left: left - reach,
      right: left + reach,
      top: top - line / 2,
      bottom: top + line / 2,
    };
    if (taken.some((other) => touches(box, other))) continue;
    taken.push(box);
    context.strokeText(name, left, top);
    context.fillText(name, left, top);
  }
}
