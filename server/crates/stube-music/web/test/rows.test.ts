import "../../../../../web/packages/tokens/dist/tokens.css";
import type { MountHandle } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { within } from "@testing-library/dom";
import { afterEach, expect, test } from "vitest";
import { page } from "vitest/browser";
import { mount } from "../src/index.ts";
import { axeViolations } from "./axe.ts";

const id = (kind: string, n: number) =>
  `stube:music:${kind}:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b1${String(n)}`;
const artists = [{ id: id("artist", 1), name: "Orchid Relay", artwork: null }];
const album = { id: id("album", 1), title: "Copper Arc", artwork: null };
const songs = [
  { id: id("track", 1), title: "Moss", artists, duration_ms: 222_400 },
  { id: id("track", 2), title: "Fern", artists, duration_ms: 3_723_000 },
  { id: id("track", 3), title: "Sage", artists, duration_ms: null },
];

let handle: MountHandle | undefined;
const el = document.createElement("div");
afterEach(async () => {
  await handle?.unmount();
  handle = undefined;
  el.remove();
  await page.viewport(360, 740);
});

async function open(route: string, width: number) {
  await page.viewport(width, 700);
  el.style.cssText = `position:fixed;inset:0 auto auto 0;width:${String(width)}px;height:700px`;
  document.body.append(el);
  const ctx = createTestContext({
    route,
    module: { id: "music", version: "1" },
    api: {
      ["GET /api/music/v1/albums/" + album.id]: {
        ...album,
        discs: [
          {
            number: 1,
            tracks: songs.map((song, n) => ({
              ...song,
              track_number: [9, 100, null][n],
            })),
          },
        ],
      },
      "GET /api/music/v1/albums": { items: [album] },
      "GET /api/music/v1/artists": {
        items: artists.map((artist) => ({ ...artist, track_count: 3 })),
      },
      "GET /api/music/v1/tracks": {
        items: songs.map((song) => ({ ...song, album })),
      },
    },
  });
  handle = await mount(el, ctx);
  return within(el);
}
const box = (element: Element) => element.getBoundingClientRect();
const rows = () => [...el.querySelectorAll<HTMLElement>(".track")];
const words = (row: HTMLElement) => row.innerText.split(/\s*\n\s*/);

test("music_song_rows_of_an_album_have_number_and_length", async () => {
  const ui = await open("/album/" + album.id, 880);
  await ui.findByText("Moss");

  expect(rows().map(words)).toEqual([
    ["9", "Moss", "Orchid Relay", "3:42"],
    ["100", "Fern", "Orchid Relay", "1:02:03"],
    ["Sage", "Orchid Relay"],
  ]);
  const titles = ["Moss", "Fern", "Sage"].map((t) => box(ui.getByText(t)).left);
  expect(Math.max(...titles) - Math.min(...titles)).toBeLessThan(0.5);
  expect(box(ui.getByText("3:42")).right).toBeCloseTo(
    box(ui.getByText("1:02:03")).right,
    0,
  );
  expect(await axeViolations(el)).toEqual([]);
});

test("music_song_rows_are_as_low_as_a_list_of_files", async () => {
  const ui = await open("/tracks", 880);
  const title = await ui.findByText("Moss");

  const [first, second] = rows().map(box);
  expect((second?.top ?? 0) - (first?.top ?? 0)).toBeLessThanOrEqual(40);
  expect(getComputedStyle(title).fontWeight).toBe("400");
  const artist = ui.getAllByText("Orchid Relay")[0];
  if (!artist) throw new Error("no artist");
  expect(box(artist).left).toBeGreaterThan(box(title).right);
  // A list of songs from many albums has no numbers.
  expect(rows().map(words)[0]).toEqual(["Moss", "Orchid Relay", "3:42"]);
});

test("music_narrow_song_rows_put_the_artist_below", async () => {
  const ui = await open("/tracks", 320);
  const title = await ui.findByText("Moss");
  const artist = ui.getAllByText("Orchid Relay")[0];
  if (!artist) throw new Error("no artist");

  expect(box(artist).top).toBeGreaterThanOrEqual(box(title).bottom);
  expect(box(ui.getByText("3:42")).right).toBeLessThanOrEqual(310);
  for (const row of rows()) expect(box(row).height).toBeGreaterThanOrEqual(44);
  const view = el.querySelector(".view");
  expect(view?.scrollWidth).toBe(view?.clientWidth);
});

test("music_artists_are_round_and_start_where_the_name_of_the_page_does", async () => {
  const ui = await open("/artists", 880);
  const cover = (await ui.findByText("Orchid Relay"))
    .closest("button")
    ?.querySelector(".cover");
  if (!cover) throw new Error("no picture");

  expect(parseFloat(getComputedStyle(cover).borderRadius)).toBeGreaterThan(
    box(cover).width / 2,
  );
  const name = ui.getByRole("heading", { name: "Artists" });
  expect(box(cover).left).toBeCloseTo(box(name).left, 0);
});

test("music_the_chosen_view_is_marked_but_is_no_main_action", async () => {
  const ui = await open("/artists", 320);
  const chosen = ui.getByRole("button", { name: "Artists", current: "page" });
  const other = ui.getByRole("button", { name: "Albums" });

  const border = (button: Element) => getComputedStyle(button).borderTopColor;
  const accent = document.createElement("i");
  accent.style.borderTop = "1px solid var(--accent)";
  el.append(accent);
  expect(border(chosen)).not.toBe(border(accent));
  expect(border(chosen)).not.toBe(border(other));
  accent.remove();
});
