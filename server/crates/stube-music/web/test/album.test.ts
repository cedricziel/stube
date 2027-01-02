import "../../../../../web/packages/tokens/dist/tokens.css";
import type { MountHandle } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { within } from "@testing-library/dom";
import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { largeText } from "../../../../../web/packages/ui/test/large-text.ts";
import { mount } from "../src/index.ts";
import { axeViolations } from "./axe.ts";
import { silence } from "./silence.ts";

const id = (kind: string, n: number) =>
  `stube:music:${kind}:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b1${String(n)}`;
const relay = { id: id("artist", 1), name: "Orchid Relay" };
const guest = { id: id("artist", 2), name: "Ada Fern" };
const LONG = "The long way home through the valley of the moss and the fern";
const song = (n: number, title: string, artists = [relay]) => ({
  id: id("track", n),
  title,
  artists,
  track_number: n,
  duration_ms: 200_000,
});
const album = {
  id: id("album", 1),
  title: "Copper Arc",
  year: 2024,
  artwork: null,
  compilation: false,
  track_count: 4,
  duration_ms: 4_320_000,
};
const songs = [
  song(1, LONG),
  song(2, "Fern", [relay, guest]),
  song(3, "Sage"),
  song(4, "Moss"),
];

let handle: MountHandle | undefined;
const el = document.createElement("div");
afterEach(async () => {
  await handle?.unmount();
  handle = undefined;
  el.remove();
  largeText(1);
  document.documentElement.style.removeProperty("font-size");
  await page.viewport(360, 740);
});

/** Music as it stands on a phone, between its title bar and the bar at the bottom. */
async function open(
  route: string,
  { width = 320, height = 520, tracks = songs, locale = "en" } = {},
) {
  await page.viewport(width, height);
  el.style.cssText = `position:fixed;inset:0 auto auto 0;width:${String(width)}px;height:${String(height)}px`;
  document.body.append(el);
  const ctx = createTestContext({
    route,
    module: { id: "music", version: "1" },
    session: { locale },
    api: {
      "GET /api/music/v1/albums": { items: [album] },
      ["GET /api/music/v1/albums/" + album.id]: {
        ...album,
        discs: [{ number: 1, tracks }],
      },
      "GET /api/music/v1/artists": { items: [relay] },
      ["GET /api/music/v1/artists/" + relay.id]: {
        ...relay,
        albums: [album],
        appears_on: [],
      },
      "GET /api/music/v1/tracks": { items: [] },
    },
  });
  const clip = silence(20);
  (ctx.api as { mediaUrl(path: string): string }).mediaUrl = () => clip;
  handle = await mount(el, ctx);
  return { ctx, ui: within(el) };
}
const box = (element: Element | null | undefined) => {
  if (!element) throw new Error("nothing to measure");
  return element.getBoundingClientRect();
};
const head = () => el.querySelector(".head");
const words = () =>
  [...(head()?.querySelectorAll("h2, p") ?? [])].map((p) => p.textContent);

test("an album says who made it, when, and how long it is", async () => {
  const { ui } = await open("/album/" + album.id, { width: 880 });
  await ui.findByRole("heading", { level: 2, name: "Copper Arc" });
  expect(words()).toEqual([
    "Copper Arc",
    "Orchid Relay",
    "2024 · 4 tracks · 1 hr 12 min",
  ]);
  expect(await axeViolations(el)).toEqual([]);
});

test("an album by many names none of them", async () => {
  const { ui } = await open("/album/" + album.id, {
    tracks: [song(1, "Moss"), song(2, "Fern", [guest])],
  });
  await ui.findByRole("heading", { level: 2, name: "Copper Arc" });
  expect(words()[1]).toBe("Various artists");
});

test.each([320, 390, 880, 1280])(
  "the square cover stands to the left of the words at %i px",
  async (width) => {
    const { ui } = await open("/album/" + album.id, { width });
    const title = await ui.findByRole("heading", { level: 2 });
    const cover = box(head()?.querySelector(".large"));
    expect(Math.abs(cover.width - cover.height)).toBeLessThan(1);
    const about = [
      title,
      ui.getByRole("button", { name: "Play album" }),
      ...(head()?.querySelectorAll("p") ?? []),
    ];
    for (const each of about) {
      expect(box(each).left).toBeGreaterThan(cover.right);
      expect(box(each).right).toBeLessThanOrEqual(width - 10);
    }
  },
);

test.each([320, 390])(
  "a phone of %i px shows three songs above the player",
  async (width) => {
    const tracks = ["Walk by the harbour", "Fern", "Sage", "Moss"].map(
      (title, n) => song(n + 1, title),
    );
    const { ui } = await open("/album/" + album.id, { width, tracks });
    await userEvent.click(
      await ui.findByRole("button", { name: "Play album" }),
    );
    const player = await ui.findByRole("region", { name: "Player" });
    const rows = [...el.querySelectorAll(".track")];
    expect(box(rows[2]).bottom).toBeLessThanOrEqual(box(player).top);
  },
);

test("the way back leads to where they came from", async () => {
  const { ctx, ui } = await open("/artists");
  const back = () => ui.queryByRole("button", { name: "Back" });
  await userEvent.click(await ui.findByText("Orchid Relay"));
  await userEvent.click(await ui.findByText("Copper Arc"));
  await ui.findByRole("button", { name: "Play album" });

  await userEvent.click(back() ?? el);
  expect(ctx.route.path).toBe("/artist/" + relay.id);
  await ui.findByText("Copper Arc");
  await userEvent.click(back() ?? el);
  expect(ctx.route.path).toBe("/artists");
  await vi.waitFor(() => {
    expect(back()).toBeNull();
  });
});

test("an album opened by its address leads back to the albums", async () => {
  const { ctx, ui } = await open("/album/" + album.id, { width: 880 });
  const back = await ui.findByRole("button", { name: "Back" });
  const name = ui.getByRole("heading", { level: 1, name: "Albums" });
  expect(box(back).right).toBeLessThanOrEqual(box(name).left);
  await userEvent.click(back);
  expect(ctx.route.path).toBe("/albums");
});

test("a narrow page has the way back where the switch was", async () => {
  const { ui } = await open("/album/" + album.id);
  const back = await ui.findByRole("button", { name: "Back" });
  expect(box(back).left).toBeLessThan(box(back).width);
  expect(box(ui.getByRole("heading", { level: 1 })).width).toBeGreaterThan(20);
  expect(
    box(ui.getByRole("button", { name: "Search tracks" })).right,
  ).toBeLessThanOrEqual(310);
});

test.each([320, 880])(
  "the player keeps a long title on one line at %i px and its play button is the largest",
  async (width) => {
    const { ui } = await open("/album/" + album.id, { width });
    await userEvent.click(
      await ui.findByRole("button", { name: "Play album" }),
    );
    const player = await ui.findByRole("region", { name: "Player" });
    const title = box(within(player).getByText(LONG));
    expect(title.height).toBeLessThan(30);
    expect(title.right).toBeLessThanOrEqual(width - 10);
    const pause = box(within(player).getByRole("button", { name: "Pause" }));
    const next = box(
      within(player).getByRole("button", { name: "Next track" }),
    );
    expect(pause.width).toBeGreaterThan(next.width);
    expect(pause.width).toBe(pause.height);
  },
);

test("large text keeps the title whole and nothing scrolls sideways", async () => {
  document.documentElement.style.fontSize = "32px";
  largeText(2);
  const { ui } = await open("/album/" + album.id);
  const title = await ui.findByRole("heading", { level: 2 });
  expect(title.scrollWidth).toBeLessThanOrEqual(title.clientWidth);
  expect(box(title).width).toBeGreaterThan(150);
  const view = el.querySelector(".view");
  expect(view?.scrollWidth).toBe(view?.clientWidth);
});
