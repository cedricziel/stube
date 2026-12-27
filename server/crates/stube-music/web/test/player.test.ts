import "../../../../../web/packages/tokens/dist/tokens.css";
import { createTestContext } from "@stube/sdk/testing";
import { within } from "@testing-library/dom";
import { afterEach, expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { mount } from "../src/index.ts";
import { axeViolations } from "./axe.ts";

const id = (kind: string, n: number) =>
  `stube:music:${kind}:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b1${String(n)}`;
const track = (n: number, title: string) => ({
  id: id("track", n),
  title,
  artists: [{ id: id("artist", 1), name: "Orchid Relay" }],
});
const tracks = [track(1, "Moss"), track(2, "Fern"), track(3, "Sage")];
const album = { id: id("album", 1), title: "Copper Arc" };

/** A silent mono 8-bit WAV. */
function silence(seconds: number): string {
  const samples = Math.round(8000 * seconds);
  const view = new DataView(new ArrayBuffer(44 + samples));
  const text = (at: number, value: string) => {
    new Uint8Array(view.buffer).set(new TextEncoder().encode(value), at);
  };
  text(0, "RIFF");
  view.setUint32(4, 36 + samples, true);
  text(8, "WAVEfmt ");
  for (const [at, value] of [
    [16, 16],
    [24, 8000],
    [28, 8000],
  ] as const)
    view.setUint32(at, value, true);
  for (const [at, value] of [
    [20, 1],
    [22, 1],
    [32, 1],
    [34, 8],
  ] as const)
    view.setUint16(at, value, true);
  text(36, "data");
  view.setUint32(40, samples, true);
  new Uint8Array(view.buffer, 44).fill(128);
  return URL.createObjectURL(new Blob([view], { type: "audio/wav" }));
}

const closers: (() => Promise<void>)[] = [];
afterEach(async () => {
  for (const close of closers.splice(0)) await close();
});

interface Options {
  seconds?: number;
  route?: string;
}

function open({ seconds = 20, route = "/album/" + album.id }: Options = {}) {
  const ctx = createTestContext({
    route,
    module: { id: "music", version: "1" },
    api: {
      ["GET /api/music/v1/albums/" + album.id]: {
        ...album,
        discs: [{ number: 1, tracks }],
      },
      "GET /api/music/v1/artists": { items: [] },
      "GET /api/music/v1/tracks": { items: tracks },
    },
  });
  const clip = silence(seconds);
  (ctx.api as { mediaUrl(path: string): string }).mediaUrl = (path) => {
    const n = Number(/5b1(\d)\/stream$/.exec(path)?.[1]);
    return `${clip}#${String(n)}`;
  };
  const el = document.createElement("div");
  el.style.height = "700px";
  document.body.append(el);
  const handle = mount(el, ctx);
  const ui = within(el);
  const audio = () => {
    const found = el.querySelector("audio");
    if (!found) throw new Error("no audio element");
    return found;
  };
  const player = () => within(ui.getByRole("region", { name: "Player" }));
  const close = async () => {
    await handle.unmount();
    el.remove();
  };
  closers.push(close);
  return {
    ctx,
    el,
    ui,
    audio,
    player,
    close,
    press: async (name: string) =>
      userEvent.click(await ui.findByRole("button", { name })),
    playing: (n: number) =>
      vi.waitFor(() => {
        expect(audio().src.endsWith("#" + String(n))).toBe(true);
        expect(audio().paused).toBe(false);
      }, 5000),
  };
}

test("music_album_plays_in_order", async () => {
  const { el, ui, audio, press, playing } = open({ seconds: 0.4 });
  const started: string[] = [];
  await ui.findByRole("button", { name: "Play album" });
  expect(ui.queryByRole("region", { name: "Player" })).toBeNull();
  audio().addEventListener("playing", () => {
    started.push(audio().src.slice(-2));
  });
  await press("Play album");
  await playing(3);
  await vi.waitFor(() => {
    expect(audio().ended).toBe(true);
  });
  expect(started).toEqual(["#1", "#2", "#3"]);
  expect(audio().controls).toBe(true);
  expect(await axeViolations(el)).toEqual([]);
  expect(el.scrollWidth).toBeLessThanOrEqual(el.clientWidth);
});

test("music_next_and_previous_work_from_the_keyboard", async () => {
  const { ui, player, audio, press, playing } = open();
  await press("Play Fern");
  await playing(2);
  expect(player().getByRole("status").textContent).toContain("Fern");
  expect(player().getByRole("status").textContent).toContain("Orchid Relay");
  player().getByRole("button", { name: "Next track" }).focus();
  await userEvent.keyboard("{Enter}");
  await playing(3);
  expect(
    ui.getByRole("button", { name: "Next track" }).hasAttribute("disabled"),
  ).toBe(true);
  await press("Previous track");
  await playing(2);
  audio().currentTime = 8;
  await press("Previous track");
  await vi.waitFor(() => {
    expect(audio().currentTime).toBeLessThan(3);
  });
  await playing(2);
});

test("music_keeps_playing_while_browsing_and_stops_on_close", async () => {
  const { ctx, audio, press, playing, close } = open({ route: "/tracks" });
  await press("Play Moss");
  await playing(1);
  const element = audio();
  ctx.navigate("/artists");
  await vi.waitFor(() => {
    expect(ctx.calls.api).toContain("GET /api/music/v1/artists");
  });
  expect(audio()).toBe(element);
  expect(element.paused).toBe(false);
  await close();
  expect(element.paused).toBe(true);
  expect(element.hasAttribute("src")).toBe(false);
});
