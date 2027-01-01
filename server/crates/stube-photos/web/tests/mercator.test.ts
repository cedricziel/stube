import { describe, expect, it } from "vitest";
import {
  closestExtent,
  fitting,
  leastZoom,
  MAX_ZOOM,
  moved,
  onScreen,
  parseArea,
  project,
  question,
  scaleOf,
  settle,
  zoomed,
} from "../src/mercator.ts";

const SIZE = { width: 1024, height: 768 };
const MUNICH = project(11.57, 48.14);
const sides = (bbox: string) => bbox.split(",").map(Number);

describe("The world as a square", () => {
  it("puts_the_equator_and_greenwich_in_the_middle", () => {
    expect(project(0, 0)).toEqual({ x: 0.5, y: 0.5 });
    expect(project(-180, 90).x).toBe(0);
    expect(project(-180, 90).y).toBeCloseTo(0);
    expect(project(180, -90).y).toBeCloseTo(1);
  });

  it.each(["", "1,2,3", "1,2,3,x", "1,,3,4", "1,2,3,4,5"])(
    "reads_no_area_from_%j",
    (text) => {
      expect(parseArea(text)).toBeNull();
    },
  );
});

describe("The view of a map", () => {
  it("never_shows_a_place_twice_or_beyond_the_poles", () => {
    const far = settle({ x: 1.25, y: 0, zoom: -3 }, SIZE);

    expect(far.zoom).toBe(leastZoom(SIZE));
    expect(scaleOf(far.zoom)).toBeCloseTo(SIZE.width);
    expect(far.x).toBeCloseTo(0.25);
    expect(far.y).toBeCloseTo(0.375);
  });

  it("keeps_the_world_in_the_middle_of_a_tall_phone", () => {
    expect(
      settle({ x: 0.5, y: 0.2, zoom: 0 }, { width: 390, height: 700 }).y,
    ).toBe(0.5);
  });

  it("keeps_what_is_under_the_pointer_while_it_zooms", () => {
    const view = { ...MUNICH, zoom: 5 };
    const at = { x: 200, y: -120 };
    const before = {
      x: view.x + at.x / scaleOf(5),
      y: view.y + at.y / scaleOf(5),
    };

    const { left, top } = onScreen(before, zoomed(view, SIZE, 2, at), SIZE);

    expect(left).toBeCloseTo(SIZE.width / 2 + at.x);
    expect(top).toBeCloseTo(SIZE.height / 2 + at.y);
  });

  it("follows_the_hand_over_the_180th_meridian", () => {
    const fiji = project(179.9, -17);
    const view = { ...project(-179.9, -17), zoom: 6 };

    expect(onScreen(fiji, view, SIZE).left).toBeCloseTo(
      SIZE.width / 2 - (0.2 / 360) * scaleOf(6),
    );
    expect(moved(view, SIZE, { x: 100, y: 0 }).x).toBeGreaterThan(0.99);
  });

  it("fits_an_area_and_stops_at_the_closest_zoom", () => {
    const italy = { west: 7, south: 37, east: 18, north: 47 };
    const view = fitting(italy, SIZE);

    for (const [longitude, latitude] of [
      [italy.west, italy.north],
      [italy.east, italy.south],
    ] as const) {
      const { left, top } = onScreen(project(longitude, latitude), view, SIZE);
      expect(left).toBeGreaterThan(40);
      expect(left).toBeLessThan(SIZE.width - 40);
      expect(top).toBeGreaterThan(40);
      expect(top).toBeLessThan(SIZE.height - 40);
    }
    const spot = { west: 11.5, south: 48.1, east: 11.5, north: 48.1 };
    expect(fitting(spot, SIZE).zoom).toBe(MAX_ZOOM);
    expect(closestExtent(spot)).toBe(0);
  });

  it("fits_an_area_that_crosses_the_180th_meridian", () => {
    const fiji = { west: 177, south: -19, east: -178, north: -16 };

    const view = fitting(fiji, SIZE);

    expect(view.x).toBeCloseTo((179.5 + 180) / 360);
    expect(view.zoom).toBeGreaterThan(6);
  });
});

describe("What the map asks for", () => {
  it("asks_for_whole_cells_around_what_is_seen", () => {
    const view = { ...MUNICH, zoom: 6 };

    const { bbox, zoom } = question(view, SIZE);

    expect(zoom).toBe(5);
    const [west = 0, south = 0, east = 0, north = 0] = sides(bbox);
    const cells = 2 ** (zoom + 2);
    for (const longitude of [west, east]) {
      const cell = ((longitude + 180) / 360) * cells;
      expect(cell).toBeCloseTo(Math.round(cell), 4);
    }
    const half = (SIZE.width / 2 / scaleOf(6)) * 360;
    expect(west).toBeLessThanOrEqual(11.57 - half);
    expect(east).toBeGreaterThanOrEqual(11.57 + half);
    expect(south).toBeLessThan(48.14);
    expect(north).toBeGreaterThan(48.14);
    // A short move shows the same cells, so nothing is asked for again.
    expect(question(moved(view, SIZE, { x: 1, y: 1 }), SIZE).bbox).toBe(bbox);
  });

  it("asks_for_the_whole_world_from_afar", () => {
    const view = settle({ x: 0.5, y: 0.5, zoom: 0 }, SIZE);

    const [west, , east] = sides(question(view, SIZE).bbox);

    expect([west, east]).toEqual([-180, 180]);
    expect(
      question(settle({ ...view, zoom: 0 }, { width: 390, height: 700 }), {
        width: 390,
        height: 700,
      }).bbox,
    ).toBe("-180,-90,180,90");
  });

  it("asks_over_the_180th_meridian_with_the_west_greater_than_the_east", () => {
    const view = { ...project(180, -17), zoom: 6 };

    const [west = 0, , east = 0] = sides(question(view, SIZE).bbox);

    expect(west).toBeGreaterThan(160);
    expect(east).toBeLessThan(-160);
  });
});
