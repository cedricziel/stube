import "../../../../../web/packages/tokens/dist/tokens.css";
import type { MountHandle } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { within } from "@testing-library/dom";
import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { mount } from "../src/index.ts";
import { axeViolations } from "./axe.ts";

const uuid = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";
const artist = { id: "stube:music:artist:" + uuid, name: "Orchid Relay" };
const album = {
  id: "stube:music:album:" + uuid,
  title: "Copper Arc",
  artwork: null,
};
const songs = ["Moss", "Fern"].map((title, n) => ({
  id: `stube:music:track:${uuid.slice(0, -1)}${String(n)}`,
  title,
  artists: [artist],
  album,
}));

let handle: MountHandle | undefined;
const el = document.createElement("div");
afterEach(async () => {
  await handle?.unmount();
  handle = undefined;
  el.remove();
  await page.viewport(360, 740);
});

async function open(route: string, width: number) {
  await page.viewport(width, 600);
  el.style.cssText = `position:fixed;inset:0 auto auto 0;width:${String(width)}px;height:600px`;
  document.body.append(el);
  const ctx = createTestContext({
    route,
    module: { id: "music", version: "1" },
    api: {
      "GET /api/music/v1/albums": { items: [album] },
      ["GET /api/music/v1/albums/" + album.id]: {
        ...album,
        discs: [{ number: 1, tracks: songs }],
      },
      "GET /api/music/v1/artists": { items: [artist] },
      ["GET /api/music/v1/artists/" + artist.id]: {
        ...artist,
        albums: [],
        appears_on: [],
      },
      "GET /api/music/v1/tracks": { items: songs },
      "GET /api/music/v1/tracks?q=Moss": { items: [songs[0]] },
    },
  });
  const setTitle = vi.spyOn(ctx.window, "setTitle");
  handle = await mount(el, ctx);
  return { ctx, setTitle, ui: within(el) };
}
const box = (element: Element) => element.getBoundingClientRect();

test("music_wide_window_has_a_sidebar_and_the_name_of_the_page", async () => {
  const { ui } = await open("/albums", 880);
  const album = await ui.findByText("Copper Arc");

  const views = ui.getByRole("navigation", { name: "Library" });
  expect(box(views).right).toBeLessThanOrEqual(box(album).left);
  within(views).getByRole("button", { name: "Albums", current: "page" });
  const heading = ui.getByRole("heading", { level: 1, name: "Albums" });
  expect(box(heading).width).toBeGreaterThan(20);
  await userEvent.click(within(views).getByRole("button", { name: "Artists" }));
  await ui.findByText("Orchid Relay");
  ui.getByRole("heading", { level: 1, name: "Artists" });
  expect(await axeViolations(el)).toEqual([]);
});

test("music_narrow_page_has_the_switch_in_its_bar", async () => {
  const { ui } = await open("/artists", 320);
  await ui.findByText("Orchid Relay");

  const views = ui.getByRole("navigation", { name: "Library" });
  const search = ui.getByRole("button", { name: "Search tracks" });
  for (const button of [...within(views).getAllByRole("button"), search]) {
    expect(box(button).height).toBeGreaterThanOrEqual(36);
    expect(box(button).right).toBeLessThanOrEqual(310);
  }
  // One line.
  expect(box(search).top).toBeLessThan(box(views).bottom);
  expect(box(search).left).toBeGreaterThan(box(views).right);
  // A screen reader still hears which page this is.
  ui.getByRole("heading", { level: 1, name: "Artists" });
  expect(await axeViolations(el)).toEqual([]);
});

test.each([320, 880])(
  "music_search_opens_from_any_page_and_closes_again_at_%i",
  async (width) => {
    const { ctx, ui } = await open("/artists", width);
    await ui.findByText("Orchid Relay");
    expect(ui.queryByRole("searchbox")).toBeNull();

    await userEvent.click(ui.getByRole("button", { name: "Search tracks" }));
    const field = await ui.findByRole("searchbox", { name: "Track title" });
    await vi.waitFor(() => {
      expect(document.activeElement).toBe(field);
    });
    await ui.findByText("Fern");
    await userEvent.keyboard("Moss{Enter}");
    await vi.waitFor(() => {
      expect(ui.queryByText("Fern")).toBeNull();
    });
    await ui.findByText("Moss");
    const close = ui.getByRole("button", { name: "Close search" });
    for (const control of [field, ui.getByRole("button", { name: "Find" })])
      expect(box(control).top).toBeGreaterThanOrEqual(box(close).bottom);
    expect(box(field).left).toBeCloseTo(
      width === 320 ? 12 : box(ui.getByRole("heading", { level: 1 })).left,
      0,
    );

    if (width === 320) await userEvent.click(close);
    else {
      await userEvent.click(field);
      await userEvent.keyboard("{Escape}");
    }
    await ui.findByText("Fern");
    expect(ui.queryByRole("searchbox")).toBeNull();
    expect(ctx.route.query.get("q")).toBeNull();
    expect(document.activeElement).toBe(
      ui.getByRole("button", { name: "Search tracks" }),
    );
  },
);

test("music_an_address_with_a_search_shows_its_field", async () => {
  const { ui } = await open("/tracks?q=Moss", 880);
  await ui.findByText("Moss");

  expect(ui.getByRole<HTMLInputElement>("searchbox").value).toBe("Moss");
});

test("music_window_is_named_after_the_open_album_or_artist", async () => {
  const { ctx, setTitle, ui } = await open("/album/" + album.id, 880);
  await ui.findByText("Moss");
  expect(setTitle).toHaveBeenLastCalledWith("Music · Copper Arc");

  ctx.navigate("/artist/" + artist.id);
  await vi.waitFor(() => {
    expect(setTitle).toHaveBeenLastCalledWith("Music · Orchid Relay");
  });
  ctx.navigate("/albums");
  await vi.waitFor(() => {
    expect(setTitle).toHaveBeenLastCalledWith("Music");
  });
});
