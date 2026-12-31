import "../../../../../web/packages/tokens/dist/tokens.css";
import { createTestContext } from "@stube/sdk/testing";
import { within } from "@testing-library/dom";
import { afterEach, expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { pressAndHold } from "../../../../../web/packages/ui/test/browser/touch.ts";
import { mount } from "../src/index.ts";
import { axeViolations } from "./axe.ts";
import { silence } from "./silence.ts";

const id = (kind: string, n: number) =>
  `stube:music:${kind}:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b1${String(n)}`;
const artist = { id: id("artist", 1), name: "Orchid Relay" };
const track = (n: number, title: string) => ({
  id: id("track", n),
  title,
  artists: [artist],
});
const tracks = [track(1, "Moss"), track(2, "Fern")];
const album = { id: id("album", 1), title: "Copper Arc" };

let close: (() => Promise<void>) | undefined;
afterEach(async () => {
  await close?.();
});

async function open(
  route: string,
  name: string,
  readable = true,
  more: NonNullable<Parameters<typeof createTestContext>[0]>["api"] = {},
) {
  const detail = { ...album, discs: [{ number: 1, tracks }] };
  const ctx = createTestContext({
    route,
    module: { id: "music", version: "1" },
    api: {
      "GET /api/music/v1/albums": { items: [album] },
      ["GET /api/music/v1/albums/" + album.id]: readable
        ? detail
        : () => new Response(null, { status: 404 }),
      "GET /api/music/v1/artists": { items: [artist] },
      "GET /api/music/v1/tracks": { items: tracks },
      ...more,
    },
  });
  // Without sound the player skips each track, and says so.
  const clip = silence(20);
  (ctx.api as { mediaUrl(path: string): string }).mediaUrl = () => clip;
  const el = document.createElement("div");
  el.style.height = "700px";
  document.body.append(el);
  const handle = mount(el, ctx);
  close = async () => {
    await (await handle).unmount();
    el.remove();
  };
  const ui = within(el);
  return { ctx, el, ui, row: await ui.findByText(name) };
}
/** The player, once it sounds. */
async function playing(el: HTMLElement) {
  await vi.waitFor(() => {
    const audio = el.querySelector("audio");
    expect(audio?.readyState).toBeGreaterThan(0);
    expect(audio?.paused).toBe(false);
  }, 5000);
  const player = within(within(el).getByRole("region", { name: "Player" }));
  expect(player.queryByRole("alert")).toBeNull();
  return player.getByRole("status").textContent;
}
const menu = () =>
  document.querySelector<HTMLElement>("[role=menu]:popover-open");
const items = () => [
  ...(menu()?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? []),
];
const offered = () =>
  items().map((item) => item.textContent.replace(/\s+/g, " ").trim());
const rightClick = (element: Element) =>
  userEvent.click(element, { button: "right" });
async function choose(name: string) {
  const found = items().find((item) => item.textContent.trim() === name);
  if (!found) throw new Error(`${name} is not offered`);
  await userEvent.click(found);
}

test("a track plays from its menu, and the next ones follow", async () => {
  const { el, row } = await open("/tracks", "Fern");
  await rightClick(row);
  expect(menu()?.getAttribute("aria-label")).toBe("Actions for Fern");
  expect(offered()).toEqual(["Play", "Open Enter"]);
  expect(await axeViolations(el)).toEqual([]);
  await choose("Play");
  expect(await playing(el)).toContain("Fern");
});

test("an album plays from the list by keyboard", async () => {
  const { el, row } = await open("/albums", "Copper Arc");
  row.closest("button")?.focus();
  await userEvent.keyboard("{Shift>}{F10}{/Shift}");
  expect(offered()).toEqual(["Play album", "Open Enter"]);
  await userEvent.keyboard("{Enter}");
  expect(await playing(el)).toContain("Moss");
  expect(document.activeElement).toBe(row.closest("button"));
});

test("an album that answers late does not replace the one chosen since", async () => {
  const slow = { id: id("album", 2), title: "Slow Tide" };
  let answer: () => void = () => undefined;
  const { ctx, el, ui, row } = await open("/albums", "Copper Arc", true, {
    "GET /api/music/v1/albums": { items: [album, slow] },
    ["GET /api/music/v1/albums/" + slow.id]: () =>
      new Promise<Response>((resolve) => {
        answer = () => {
          resolve(
            Response.json({
              ...slow,
              discs: [{ number: 1, tracks: [track(3, "Sage")] }],
            }),
          );
        };
      }),
  });
  await rightClick(ui.getByText("Slow Tide"));
  await choose("Play album");
  await vi.waitFor(() => {
    expect(ctx.calls.api).toContain("GET /api/music/v1/albums/" + slow.id);
  });
  await rightClick(row);
  await choose("Play album");
  expect(await playing(el)).toContain("Moss");
  answer();
  await new Promise((resolve) => setTimeout(resolve, 100));
  expect(await playing(el)).toContain("Moss");
});

test("says so when an album cannot be heard any more", async () => {
  const { ctx, ui, row } = await open("/albums", "Copper Arc", false);
  await rightClick(row);
  await choose("Play album");
  await vi.waitFor(() => {
    expect(ctx.calls.toast[0]?.message).toBe(
      "This album is no longer available to you.",
    );
  });
  expect(ui.queryByRole("region", { name: "Player" })).toBeNull();
});

test("press and hold opens the menu of an artist and not the artist", async () => {
  const { ctx, row } = await open("/artists", "Orchid Relay");
  await pressAndHold(row);
  expect(offered()).toEqual(["Open Enter"]);
  expect(ctx.calls.navigate).toEqual([]);
});
