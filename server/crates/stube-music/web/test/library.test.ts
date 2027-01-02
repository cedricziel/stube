import "../../../../../web/packages/tokens/dist/tokens.css";
import { createTestContext } from "@stube/sdk/testing";
import { fireEvent, within } from "@testing-library/dom";
import { expect, test } from "vitest";
import { mount } from "../src/index.ts";

const uuid = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";
const artist = { id: "stube:music:artist:" + uuid, name: "Orchid Relay 1836" };
const album = { id: "stube:music:album:" + uuid, title: "Copper Arc" };
const track = {
  id: "stube:music:track:" + uuid,
  title: "Moss Signal",
  artists: [artist],
  album,
  file_name: "moss.flac",
};
const api = {
  "GET /api/music/v1/albums": { items: [album], next_cursor: "next" },
  "GET /api/music/v1/albums?cursor=next": {
    items: [{ ...album, id: album.id.replace(/0$/, "1"), title: "Second Arc" }],
  },
  "GET /api/music/v1/artists": { items: [artist] },
  ["GET /api/music/v1/artists/" + artist.id]: {
    ...artist,
    albums: [album],
    appears_on: [],
  },
  ["GET /api/music/v1/albums/" + album.id]: {
    ...album,
    discs: [{ number: 1, tracks: [track] }],
  },
  "GET /api/music/v1/tracks": { items: [] },
  "GET /api/music/v1/tracks?q=Moss": { items: [track] },
  ["GET /api/music/v1/tracks/" + track.id]: track,
};
function open(route = "/", fixtures: Record<string, unknown> = api) {
  const ctx = createTestContext({
    route,
    api: fixtures,
    module: { id: "music", version: "1" },
  });
  const el = document.createElement("div");
  document.body.append(el);
  const handle = mount(el, ctx);
  const ui = within(el);
  return {
    ctx,
    ui,
    el,
    click: async (name: string) => fireEvent.click(await ui.findByText(name)),
    view: async (name: string) =>
      fireEvent.click(await ui.findByRole("button", { name })),
    close: async () => {
      await (await handle).unmount();
      el.remove();
    },
  };
}

/** What the page asked for besides the progress with mounted folders. */
const asked = (ctx: ReturnType<typeof createTestContext>) =>
  ctx.calls.api.filter((call) => !call.endsWith("/v1/library"));

test("tells who manages the household how far Music is with mounted folders", async () => {
  const progress = async (mounted: unknown) => {
    const { ui, close } = open("/", {
      ...api,
      "GET /api/music/v1/library": { mounted },
    });
    await ui.findByText(album.title);
    await new Promise((done) => setTimeout(done));
    const line = ui.queryByText(/mounted folders/)?.textContent.trim();
    await close();
    return line?.replace(/\s+/g, " ");
  };
  expect(await progress({ total: 1204, waiting: 1084 })).toBe(
    "Music has read 120 of 1,204 songs from mounted folders.",
  );
  expect(await progress({ total: 1204, waiting: 0 })).toBeUndefined();
  expect(await progress(null)).toBeUndefined();
});

test("music_library_navigation", async () => {
  const { ctx, ui, el, click, view, close } = open();
  await ui.findByText(album.title);
  await ui.findByText("Second Arc");
  expect(asked(ctx)).toHaveLength(2);
  await view("Artists");
  await click(artist.name);
  await click(album.title);
  await click(track.title);
  await ui.findByText(track.file_name);
  expect(ctx.calls.navigate.at(-1)?.path).toBe("/track/" + track.id);
  // Back to the album, the artist and the artists.
  for (let n = 0; n < 3; n++) await view("Back");
  await view("Tracks");
  await ui.findByText("No tracks yet");
  fireEvent.click(ui.getByRole("button", { name: "Search tracks" }));
  await ui.findByRole("searchbox");
  fireEvent.input(ui.getByLabelText("Track title"), {
    target: { value: "Moss" },
  });
  await click("Find");
  await click(track.title);
  await ui.findByText(track.file_name);
  expect(el.scrollWidth).toBeLessThanOrEqual(el.clientWidth);
  await close();
  const calls = asked(ctx).length;
  ctx.navigate("/albums");
  expect(asked(ctx)).toHaveLength(calls);
});

test("music_retry_and_revocation", async () => {
  let reads = 0;
  const { ctx, ui, click, close } = open("/track/" + track.id, {
    ["GET /api/music/v1/tracks/" + track.id]: () => {
      reads++;
      if (reads === 1) throw new TypeError("offline");
      if (reads === 2) return Response.json(track);
      return Response.json(
        { type: "urn:stube:problem:not-found", title: "Not found" },
        {
          status: 404,
          headers: { "content-type": "application/problem+json" },
        },
      );
    },
  });
  await click("Try again");
  await ui.findByText(track.file_name);
  window.dispatchEvent(new Event("focus"));
  await ui.findByText("Not found");
  expect(ui.getByText("Choose a library view to continue.")).toBeTruthy();
  expect(ui.queryByText(track.file_name)).toBeNull();
  expect(asked(ctx)).toHaveLength(3);
  await close();
});

test("music_file_metadata", async () => {
  const file = "stube:files:file:" + uuid;
  const path = "/play/file/" + file;
  const lookup =
    "GET /api/music/v1/tracks?" + new URLSearchParams({ file }).toString();
  const { ctx, ui, close } = open(path, {
    [lookup]: { items: [track] },
    ["GET /api/music/v1/tracks/" + track.id]: {
      ...track,
      artists: [artist, artist],
    },
  });
  await ui.findByText(track.file_name);
  expect(ui.getAllByText(artist.name)).toHaveLength(2);
  expect(asked(ctx)).toHaveLength(2);
  await close();
  const denied = open(path, { [lookup]: { items: [] } });
  await denied.ui.findByText("Track unavailable");
  expect(asked(denied.ctx)).toHaveLength(1);
  await denied.close();
});
