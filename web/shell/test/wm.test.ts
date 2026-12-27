import { describe, expect, it } from "vitest";
import {
  CASCADE,
  MAX_WINDOWS,
  TITLE_BAR_HEIGHT,
  close,
  createDesktop,
  desktopArea,
  grabAt,
  initialArea,
  focus,
  focused,
  minimise,
  move,
  nudge,
  open,
  release,
  resize,
  setArea,
  snap,
  snapPreview,
  snapZone,
  toggleMaximise,
  type AppSpec,
  type Desktop,
} from "../src/wm/index.ts";

const files: AppSpec = {
  app: "files",
  multi: true,
  defaultSize: { width: 600, height: 400 },
};
const photos: AppSpec = {
  app: "photos",
  multi: true,
  defaultSize: { width: 600, height: 400 },
};
const settings: AppSpec = { app: "settings", multi: false };

function opened(desktop: Desktop, spec: AppSpec, id: string): Desktop {
  const result = open(desktop, spec, id);
  expect(result.outcome).toBe("opened");
  return result.desktop;
}

const win = (desktop: Desktop, id: string) => {
  const found = desktop.windows.find((w) => w.id === id);
  if (!found) throw new Error(`no window ${id}`);
  return found;
};

const area = { width: 1200, height: 800 };
const topLeft = { x: 0, y: 0 };

describe("window manager", () => {
  it("cascades_by_32px", () => {
    let desktop = opened(createDesktop(area), files, "a");
    desktop = opened(desktop, photos, "b");
    const a = win(desktop, "a").rect;
    const b = win(desktop, "b").rect;
    expect(b.x - a.x).toBe(CASCADE);
    expect(b.y - a.y).toBe(CASCADE);
    expect(b).toMatchObject({ width: 600, height: 400 });
  });

  it("cascade_wraps_to_top_left_when_it_would_overflow", () => {
    let desktop = createDesktop({ width: 680, height: 470 });
    desktop = opened(desktop, files, "a");
    desktop = opened(desktop, files, "b");
    desktop = opened(desktop, files, "c");
    expect(win(desktop, "c").rect).toMatchObject({
      x: win(desktop, "a").rect.x,
      y: win(desktop, "a").rect.y,
    });
  });

  it("the_area_before_it_is_measured_already_leaves_out_the_dock", () => {
    expect(initialArea({ width: 1440, height: 900 })).toEqual({
      width: 1440,
      height: 836,
    });
  });

  it("a_new_window_opens_large_and_centred", () => {
    const wide: AppSpec = {
      ...files,
      defaultSize: { width: 880, height: 600 },
    };
    const desktop = opened(
      createDesktop({ width: 1440, height: 836 }),
      wide,
      "a",
    );
    expect(win(desktop, "a").rect).toEqual({
      x: 195,
      y: 23,
      width: 1050,
      height: 790,
    });
  });

  it("a_new_window_takes_most_of_a_small_screen", () => {
    const desktop = opened(
      createDesktop({ width: 1280, height: 736 }),
      settings,
      "a",
    );
    expect(win(desktop, "a").rect).toMatchObject({ width: 1050, height: 704 });
  });

  it("an_app_that_asks_for_a_narrow_window_keeps_its_size", () => {
    const narrow: AppSpec = {
      ...files,
      defaultSize: { width: 480, height: 600 },
    };
    const desktop = opened(
      createDesktop({ width: 1440, height: 836 }),
      narrow,
      "a",
    );
    expect(win(desktop, "a").rect).toMatchObject({ width: 480, height: 600 });
  });

  it("a_remembered_place_wins_and_stays_on_the_screen", () => {
    const desktop = opened(
      createDesktop({ width: 800, height: 600 }),
      { ...files, remembered: { x: 700, y: 500, width: 900, height: 400 } },
      "a",
    );
    expect(win(desktop, "a").rect).toEqual({
      x: 0,
      y: 200,
      width: 800,
      height: 400,
    });
  });

  it("a_second_window_does_not_open_on_the_remembered_place", () => {
    const kept: AppSpec = {
      ...files,
      remembered: { x: 100, y: 100, width: 600, height: 400 },
    };
    let desktop = opened(createDesktop(area), kept, "a");
    desktop = opened(desktop, kept, "b");
    expect(win(desktop, "b").rect).toMatchObject({ x: 132, y: 132 });
  });

  it("default_size_is_clamped_to_the_area", () => {
    const desktop = opened(
      createDesktop({ width: 500, height: 300 }),
      settings,
      "s",
    );
    expect(win(desktop, "s").rect).toMatchObject({
      x: 16,
      y: 16,
      width: 468,
      height: 268,
    });
  });

  it("cascades_from_the_focused_window_after_the_last_opened_closes", () => {
    let desktop = opened(createDesktop(area), files, "a");
    desktop = opened(desktop, files, "b");
    desktop = opened(desktop, files, "c");
    desktop = opened(close(desktop, "c"), files, "d");
    expect(win(desktop, "d").rect.x).toBe(win(desktop, "b").rect.x + CASCADE);
  });

  it("opening_a_known_id_focuses_it", () => {
    let desktop = opened(createDesktop(area), files, "a");
    desktop = opened(desktop, files, "b");
    const result = open(desktop, files, "a");
    expect(result.outcome).toBe("focused");
    expect(result.desktop.windows.map((w) => w.id)).toEqual(["a", "b"]);
  });

  it("focus_raises_and_records_mru", () => {
    let desktop = opened(createDesktop(area), files, "a");
    desktop = opened(desktop, photos, "b");
    expect(focused(desktop)?.id).toBe("b");
    desktop = focus(desktop, "a");
    expect(desktop.windows.map((w) => w.id)).toEqual(["a", "b"]);
    expect(focused(desktop)?.id).toBe("a");
  });

  it("closing_focuses_the_next_window_in_mru_order", () => {
    let desktop = opened(createDesktop(area), files, "a");
    desktop = opened(desktop, photos, "b");
    desktop = opened(desktop, files, "c");
    desktop = focus(desktop, "a");
    desktop = close(desktop, "a");
    expect(focused(desktop)?.id).toBe("c");
  });

  it("title_bar_stays_reachable", () => {
    let desktop = opened(createDesktop(area), files, "a");
    desktop = move(desktop, "a", { x: -5000, y: -50 }, topLeft);
    expect(win(desktop, "a").rect).toMatchObject({ x: 64 - 600, y: 0 });
    desktop = move(desktop, "a", { x: 5000, y: 5000 }, topLeft);
    expect(win(desktop, "a").rect).toMatchObject({
      x: area.width - 64,
      y: area.height - TITLE_BAR_HEIGHT,
    });
  });

  it("resize_stops_at_min_size", () => {
    const spec: AppSpec = { ...files, minSize: { width: 360, height: 280 } };
    let desktop = opened(createDesktop(area), spec, "a");
    const { x, y } = win(desktop, "a").rect;
    desktop = resize(desktop, "a", "se", { x: x + 100, y: y + 100 });
    expect(win(desktop, "a").rect).toEqual({ x, y, width: 360, height: 280 });
    desktop = resize(desktop, "a", "nw", { x: x + 1000, y: y + 1000 });
    expect(win(desktop, "a").rect).toEqual({ x, y, width: 360, height: 280 });
  });

  it("resize_keeps_the_title_bar_reachable", () => {
    let desktop = opened(createDesktop(area), files, "a");
    desktop = move(desktop, "a", { x: -5000, y: 0 }, topLeft);
    desktop = resize(desktop, "a", "e", { x: 0, y: 0 });
    const { x, width } = win(desktop, "a").rect;
    expect(x + width).toBe(64);
  });

  it("resize_uses_the_token_minimum_without_an_app_minimum", () => {
    let desktop = opened(createDesktop(area), files, "a");
    const { x, y } = win(desktop, "a").rect;
    desktop = resize(desktop, "a", "e", { x: x + 10, y });
    expect(win(desktop, "a").rect.width).toBe(320);
  });

  it("snap_left_fills_half", () => {
    let desktop = opened(createDesktop(area), files, "a");
    expect(snapZone(area, { x: 4, y: 400 })).toBe("left");
    desktop = release(desktop, "a", { x: 4, y: 400 });
    expect(win(desktop, "a").rect).toEqual({
      x: 0,
      y: 0,
      width: 600,
      height: 800,
    });
  });

  it("snap_from_the_window_menu_restores_on_move", () => {
    let desktop = opened(createDesktop(area), files, "a");
    const before = win(desktop, "a").rect;
    desktop = snap(desktop, "a", "right");
    expect(win(desktop, "a").rect).toEqual(
      snapPreview(area, { x: 1199, y: 400 }),
    );
    desktop = move(desktop, "a", { x: 600, y: 300 }, { x: 0.5, y: 10 });
    expect(win(desktop, "a").rect).toMatchObject({
      width: before.width,
      height: before.height,
    });
    expect(snapPreview(area, { x: 600, y: 400 })).toBeUndefined();
  });

  it("snaps_to_quarters_and_maximises_at_the_top", () => {
    expect(snapZone(area, { x: 1196, y: 2 })).toBe("top-right");
    expect(snapZone(area, { x: 3, y: 900 })).toBe("bottom-left");
    expect(snapZone(area, { x: 600, y: 0 })).toBe("maximised");
    expect(snapZone(area, { x: 600, y: 400 })).toBeUndefined();
    let desktop = opened(createDesktop(area), files, "a");
    desktop = release(desktop, "a", { x: 1199, y: 799 });
    expect(win(desktop, "a").rect).toEqual({
      x: 600,
      y: 400,
      width: 600,
      height: 400,
    });
  });

  it("moving_snapped_restores_size", () => {
    const narrow = { ...files, defaultSize: { width: 400, height: 300 } };
    let desktop = opened(createDesktop(area), narrow, "a");
    desktop = release(desktop, "a", { x: 0, y: 400 });
    expect(win(desktop, "a").rect.width).toBe(600);
    // Grab the 600 px snapped title bar at its middle and drag right.
    const grab = grabAt(desktop, "a", { x: 300, y: 20 });
    desktop = move(desktop, "a", { x: 350, y: 40 }, grab);
    const a = win(desktop, "a");
    expect(a.snapped).toBeUndefined();
    expect(a.rect).toEqual({ x: 150, y: 20, width: 400, height: 300 });
    // Later moves of the same drag keep the window under the pointer.
    desktop = move(desktop, "a", { x: 360, y: 40 }, grab);
    expect(win(desktop, "a").rect).toMatchObject({ x: 160, y: 20 });
  });

  it("maximise_excludes_dock_and_mini_player", () => {
    const viewport = { width: 1280, height: 800 };
    expect(desktopArea(viewport, "left", 80)).toEqual({
      width: 1200,
      height: 800,
    });
    let desktop = opened(
      createDesktop(desktopArea(viewport, "bottom", 80)),
      files,
      "a",
    );
    const before = win(desktop, "a").rect;
    desktop = toggleMaximise(desktop, "a");
    expect(win(desktop, "a").rect).toEqual({
      x: 0,
      y: 0,
      width: 1280,
      height: 720,
    });
    desktop = toggleMaximise(desktop, "a");
    expect(win(desktop, "a").rect).toEqual(before);
  });

  it("minimise_keeps_geometry_and_focus_restores_it_on_top", () => {
    let desktop = opened(createDesktop(area), files, "a");
    desktop = opened(desktop, photos, "b");
    const before = win(desktop, "b").rect;
    desktop = minimise(desktop, "b");
    expect(focused(desktop)?.id).toBe("a");
    desktop = focus(desktop, "b");
    expect(win(desktop, "b")).toMatchObject({ minimised: false, rect: before });
    expect(focused(desktop)?.id).toBe("b");
  });

  it("single_window_app_focuses_existing", () => {
    let desktop = opened(createDesktop(area), settings, "s");
    desktop = opened(desktop, files, "a");
    const result = open(desktop, settings, "s2");
    expect(result.outcome).toBe("focused");
    expect(result.desktop.windows.map((w) => w.id)).toEqual(["s", "a"]);
  });

  it("twenty_fifth_window_refused", () => {
    let desktop = createDesktop(area);
    for (let i = 0; i < MAX_WINDOWS; i++)
      desktop = opened(desktop, files, `w${String(i)}`);
    const result = open(desktop, files, "extra");
    expect(result.outcome).toBe("limit");
    expect(result.desktop).toBe(desktop);
  });

  it("viewport_shrink_reclamps", () => {
    let desktop = opened(createDesktop(area), files, "a");
    desktop = move(desktop, "a", { x: 1100, y: 700 }, topLeft);
    desktop = opened(desktop, photos, "b");
    desktop = release(desktop, "b", { x: 1199, y: 300 });
    desktop = setArea(desktop, { width: 800, height: 500 });
    const a = win(desktop, "a").rect;
    expect(a.x).toBeLessThanOrEqual(800 - 64);
    expect(a.y).toBeLessThanOrEqual(500 - TITLE_BAR_HEIGHT);
    expect(win(desktop, "b").rect).toEqual({
      x: 400,
      y: 0,
      width: 400,
      height: 500,
    });
  });

  it("nudging_a_maximised_window_restores_its_size", () => {
    let d = opened(createDesktop({ width: 1280, height: 800 }), files, "w");
    d = nudge(toggleMaximise(d, "w"), "w", { x: 10, y: 0 });
    expect(d.windows[0]?.snapped).toBeUndefined();
    expect(d.windows[0]?.rect).toEqual({
      x: 10,
      y: 0,
      width: 600,
      height: 400,
    });
  });
});
