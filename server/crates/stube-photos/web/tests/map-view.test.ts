import { describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { json, open, problem } from "./albums-helpers.ts";
import { CLUSTERS, ITALY, mapServer, MUNICH } from "./map-helpers.ts";
import { de } from "../src/texts/de.ts";

// jsdom lays nothing out, draws nothing and knows no media. These stay for the whole file: the map
// of one test may still come while the next one starts.
vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1024);
vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(768);
vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
vi.stubGlobal(
  "ResizeObserver",
  class {
    observe = vi.fn();
    unobserve = vi.fn();
    disconnect = vi.fn();
  },
);
vi.stubGlobal(
  "Path2D",
  class {
    moveTo = vi.fn();
    lineTo = vi.fn();
    closePath = vi.fn();
  },
);
// Without motion the map is at once where it goes.
vi.stubGlobal("matchMedia", () => ({
  matches: true,
  addEventListener: vi.fn(),
  removeEventListener: vi.fn(),
}));

const AREA = `/map/area/${encodeURIComponent(MUNICH.area)}`;
const MUNICH_NAME = "Munich, 1,234 photos";
const map = () =>
  screen.findByRole("application", { name: "Map of your photos" });
const asked = (app: ReturnType<typeof open>, path = CLUSTERS) =>
  app.requests
    .filter((request) => request.startsWith(path))
    .map((request) => new URL(request, "http://stube.test").searchParams);
const went = (app: ReturnType<typeof open>) =>
  app.ctx.calls.navigate.map(({ path }) => path);

describe("The Map screen", () => {
  it("is_offered_in_the_sections", async () => {
    const app = open("/", { other: mapServer() });
    const sections = await screen.findByRole("navigation", {
      name: "Photos sections",
    });

    await fireEvent.click(
      within(sections).getByRole("button", { name: "Map" }),
    );

    expect(went(app)).toEqual(["/map"]);
  });

  it("shows_where_photos_were_taken", async () => {
    const app = open("/map", { other: mapServer() });

    const munich = await screen.findByRole("button", { name: MUNICH_NAME });
    expect(munich.querySelector("img")?.getAttribute("src")).toContain(
      "/thumbnail/thumb?v=1",
    );
    // First whether there is anything, then what the map shows, closer.
    await waitFor(() => {
      expect(asked(app).map((query) => query.get("zoom"))).toEqual(["0", "1"]);
    });
    expect(asked(app)[0]?.get("bbox")).toBe("-180,-90,180,90");
  });

  it("names_a_cluster_by_its_place_and_count", async () => {
    const nowhere = { ...ITALY, place: undefined, count: 2 };
    open("/map", { other: mapServer(() => [MUNICH, ITALY]) });
    expect(
      await screen.findByRole("button", { name: MUNICH_NAME }),
    ).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "Italy, 20 photos" }),
    ).toBeTruthy();
    document.body.replaceChildren();

    open("/map", { other: mapServer(() => [nowhere]), texts: de });
    expect(
      await screen.findByRole("button", { name: "Verschiedene Orte, 2 Fotos" }),
    ).toBeTruthy();
  });

  it("zooms_to_a_cluster_and_opens_one_that_cannot_be_split", async () => {
    const app = open("/map", { other: mapServer() });

    await fireEvent.click(
      await screen.findByRole("button", { name: "Italy, 20 photos" }),
    );
    expect(went(app)).toEqual([]);
    expect(document.activeElement).toBe(await map());
    await waitFor(() => {
      const last = asked(app).at(-1);
      expect(Number(last?.get("zoom"))).toBeGreaterThanOrEqual(4);
      const [west = 0, , east = 0] = (last?.get("bbox") ?? "")
        .split(",")
        .map(Number);
      expect(west).toBeLessThanOrEqual(8);
      expect(east).toBeGreaterThanOrEqual(17);
    });

    await fireEvent.click(
      screen.getByRole("button", { name: "Show the whole world" }),
    );
    await fireEvent.click(screen.getByRole("button", { name: MUNICH_NAME }));
    expect(went(app)).toEqual([AREA]);
  });

  it("opens_a_single_photo_from_afar", async () => {
    const app = open("/map", { other: mapServer() });

    await fireEvent.click(
      await screen.findByRole("button", { name: "Sydney, 1 photo" }),
    );

    expect(went(app)).toEqual([
      `/map/area/${encodeURIComponent("151.2,-33.87,151.2,-33.87")}`,
    ]);
  });

  it("zooms_and_moves_by_keyboard_and_buttons", async () => {
    const app = open("/map", { other: mapServer() });
    const surface = await map();
    const out = screen.getByRole("button", { name: "Zoom out" });
    expect(out).toHaveProperty("disabled", true);

    await fireEvent.click(screen.getByRole("button", { name: "Zoom in" }));
    await fireEvent.keyDown(surface, { key: "+" });
    await fireEvent.keyDown(surface, { key: "ArrowRight" });
    expect(out).toHaveProperty("disabled", false);
    await waitFor(() => {
      expect(asked(app).at(-1)?.get("zoom")).toBe("3");
    });

    await fireEvent.click(
      screen.getByRole("button", { name: "Show the whole world" }),
    );
    expect(out).toHaveProperty("disabled", true);
  });

  it("says_that_no_photo_has_a_place", async () => {
    open("/map", { other: mapServer(() => []) });

    expect(await screen.findByText("No photo has a place yet")).toBeTruthy();
    expect(screen.queryByRole("application")).toBeNull();
  });

  it("says_that_the_map_could_not_be_loaded_and_tries_again", async () => {
    let fails = true;
    open("/map", {
      other: mapServer(() =>
        fails ? problem("The library is away", 503) : [MUNICH],
      ),
    });
    expect(await screen.findByText("The library is away")).toBeTruthy();

    fails = false;
    await fireEvent.click(screen.getByRole("button", { name: /try again/i }));

    expect(
      await screen.findByRole("button", { name: MUNICH_NAME }),
    ).toBeTruthy();
  });

  it("keeps_the_photos_when_those_of_another_view_cannot_be_loaded", async () => {
    let fails = false;
    open("/map", {
      other: mapServer(() => (fails ? problem("Away", 503) : [MUNICH])),
    });
    await screen.findByRole("button", { name: MUNICH_NAME });
    await new Promise((resolve) => setTimeout(resolve, 20));

    fails = true;
    await fireEvent.click(screen.getByRole("button", { name: "Zoom in" }));
    const note = await screen.findByText(
      "The photos here could not be loaded.",
    );
    expect(screen.getByRole("button", { name: MUNICH_NAME })).toBeTruthy();

    fails = false;
    await fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => {
      expect(note.isConnected).toBe(false);
    });
  });
});

describe("The photos of an area", () => {
  it("opens_the_photos_of_an_area", async () => {
    const app = open(AREA, { other: mapServer(() => [MUNICH]) });

    expect(
      await screen.findByRole("heading", { level: 1, name: "Munich" }),
    ).toBeTruthy();
    await screen.findByRole("listbox", { name: "Photo timeline" });
    const buckets = asked(app, "/api/photos/v1/timeline/buckets");
    expect(buckets.length).toBeGreaterThan(0);
    for (const query of buckets) {
      expect(query.get("bbox")).toBe(MUNICH.area);
      expect(query.has("view")).toBe(false);
    }
    expect(screen.queryByRole("button", { name: "Upload" })).toBeNull();

    await fireEvent.click(
      screen.getByRole("button", { name: "Back to the map" }),
    );
    expect(went(app)).toEqual(["/map"]);
  });

  it("says_that_an_area_has_no_photos_any_more", async () => {
    open(AREA, {
      other: mapServer(() => []),
      timeline: () => json({ buckets: [] }),
    });

    expect(await screen.findByText("No photos here")).toBeTruthy();
    expect(
      await screen.findByRole("heading", {
        level: 1,
        name: "Photos on the map",
      }),
    ).toBeTruthy();
  });

  it("returns_to_where_the_map_was", async () => {
    const app = open("/map", { other: mapServer() });
    await fireEvent.click(
      await screen.findByRole("button", { name: "Italy, 20 photos" }),
    );
    await waitFor(() => {
      expect(Number(asked(app).at(-1)?.get("zoom"))).toBeGreaterThanOrEqual(4);
    });
    const left = asked(app).at(-1)?.toString();

    app.ctx.navigate(AREA);
    await screen.findByRole("heading", { level: 1, name: "Munich" });
    app.ctx.navigate("/map");
    await map();

    await waitFor(() => {
      expect(asked(app).at(-1)?.toString()).toBe(left);
    });
  });
});

it.each([
  ["guest", "/map"],
  ["guest", AREA],
])("is_not_offered_to_a_%s_at_%s", async (role, path) => {
  const app = open(path, {
    other: mapServer(),
    session: { kind: "user", role },
  });

  await screen.findByRole("listbox", { name: "Photo timeline" });

  expect(app.ctx.calls.navigate).toEqual([{ path: "/", replace: true }]);
  expect(screen.queryByRole("button", { name: "Map" })).toBeNull();
  expect(asked(app)).toEqual([]);
});
