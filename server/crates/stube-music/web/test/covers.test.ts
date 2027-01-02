import "../../../../../web/packages/tokens/dist/tokens.css";
import { createTestContext } from "@stube/sdk/testing";
import { within } from "@testing-library/dom";
import { afterEach, expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import {
  pressAndHold,
  session,
} from "../../../../../web/packages/ui/test/browser/touch.ts";
import { mount } from "../src/index.ts";
import { axeViolations } from "./axe.ts";

const id = (kind: string, n: number) =>
  `stube:music:${kind}:0193a4f2-7c1e-7b3a-9f00-${String(n).padStart(12, "0")}`;
const album = (n: number, artwork: string | null = id("artwork", n)) => ({
  id: id("album", n),
  title: `Album ${String(n)}`,
  year: 1990,
  artwork,
});
const artist = { id: id("artist", 1), name: "Orchid Relay" };
const track = { id: id("track", 1), title: "Moss", artists: [artist] };
const LIST = "GET /api/music/v1/albums";
const refused = (status: number) =>
  Response.json(
    { type: "urn:stube:problem:not-found", title: "Not found", status },
    { status, headers: { "content-type": "application/problem+json" } },
  );

let close: (() => Promise<void>) | undefined;
afterEach(async () => {
  vi.useRealTimers();
  await close?.();
});

type Api = Record<string, unknown>;
function open(route: string, api: Api) {
  const ctx = createTestContext({
    route,
    module: { id: "music", version: "1" },
    api,
  });
  const picture = `data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="9" height="6"/>')}`;
  (ctx.api as { mediaUrl(path: string): string }).mediaUrl = (path) =>
    `${picture}#${path}`;
  const el = document.createElement("div");
  const frame = document.createElement("div");
  frame.style.height = "700px";
  frame.append(el);
  document.body.append(frame);
  const handle = mount(el, ctx);
  close = async () => {
    await (await handle).unmount();
    frame.remove();
  };
  return { ctx, el, ui: within(el) };
}
/** The cover next to `name`: the picture asked for, null for the placeholder, else undefined. */
function cover(ui: { getByText: (text: string) => HTMLElement }, name: string) {
  const button = ui.getByText(name).closest("button");
  const image = button?.querySelector("img");
  if (image) {
    expect(image.alt).toBe("");
    expect(image.loading).toBe("lazy");
    return image.src.split("#")[1];
  }
  return button?.querySelector("svg") ? null : undefined;
}
const picture = (n: number, size: number) =>
  `/api/music/v1/artwork/${id("artwork", n)}?size=${String(size)}`;
const tiles = (el: HTMLElement) =>
  el.querySelectorAll(".view li > button").length;

/** `count` albums in pages of 50, or of the limit asked for. */
function shelf(
  count: number,
  answer: (path: string) => Response | undefined = () => undefined,
): Api {
  const api: Api = {};
  for (const limit of [50, 200])
    for (let from = 0; from < count; from += 50) {
      const query = new URLSearchParams({
        ...(limit === 50 ? {} : { limit: String(limit) }),
        ...(from ? { cursor: String(from) } : {}),
      }).toString();
      const path = LIST + (query && "?" + query);
      const end = Math.min(from + limit, count);
      api[path] = () =>
        answer(path) ??
        Response.json({
          items: Array.from({ length: end - from }, (_, n) =>
            album(from + n + 1),
          ),
          next_cursor: end < count ? String(end) : null,
        });
    }
  return api;
}
const lists = (ctx: ReturnType<typeof createTestContext>) =>
  ctx.calls.api.filter((call) => call.startsWith(LIST));

test("albums show as tiles with their cover or a placeholder", async () => {
  const { el, ui, ctx } = open("/albums", {
    [LIST]: { items: [album(1), album(2, null)] },
  });
  await ui.findByText("Album 1");
  expect(cover(ui, "Album 1")).toBe(picture(1, 300));
  expect(cover(ui, "Album 2")).toBeNull();
  expect(ui.queryByRole("img")).toBeNull();
  expect(await axeViolations(el)).toEqual([]);

  await userEvent.click(ui.getByText("Album 2"));
  expect(ctx.calls.navigate.at(-1)?.path).toBe("/album/" + id("album", 2));
});

test("an album tile opens the menu once, by mouse, touch and keyboard", async () => {
  const { ctx, ui } = open("/albums", {
    [LIST]: { items: [album(1), album(2)] },
  });
  const tile = (await ui.findByText("Album 2")).closest("button");
  if (!tile) throw new Error("no tile");
  const shown = vi.spyOn(HTMLElement.prototype, "showPopover");
  const openedOnce = async () => {
    await vi.waitFor(() => {
      expect(
        document
          .querySelector("[role=menu]:popover-open")
          ?.getAttribute("aria-label"),
      ).toBe("Actions for Album 2");
    });
    // Longer than the release of a long press counts as one.
    await new Promise((resolve) => setTimeout(resolve, 500));
    expect(shown).toHaveBeenCalledOnce();
    expect(ctx.calls.navigate).toEqual([]);
    await userEvent.keyboard("{Escape}");
    expect(document.querySelector("[role=menu]:popover-open")).toBeNull();
    shown.mockClear();
  };
  const touch = (enabled: boolean) =>
    session().send("Emulation.setTouchEmulationEnabled", {
      enabled,
      ...(enabled ? { maxTouchPoints: 1 } : {}),
    });
  try {
    await userEvent.click(tile, { button: "right" });
    await openedOnce();
    tile.focus();
    await userEvent.keyboard("{Shift>}{F10}{/Shift}");
    await openedOnce();
    await touch(true);
    await pressAndHold(tile);
    // Some phones report the release as a click, which Chromium does not.
    tile.click();
    await openedOnce();
  } finally {
    await touch(false);
    shown.mockRestore();
  }
  // A tap still opens the album.
  await userEvent.click(tile);
  expect(ctx.calls.navigate.at(-1)?.path).toBe("/album/" + id("album", 2));
});

test("artists and tracks show a small cover", async () => {
  const { ctx, ui } = open("/artists", {
    "GET /api/music/v1/artists": {
      items: [{ ...artist, track_count: 2, artwork: id("artwork", 7) }],
    },
    "GET /api/music/v1/tracks": { items: [{ ...track, album: album(3) }] },
  });
  await ui.findByText(artist.name);
  expect(cover(ui, artist.name)).toBe(picture(7, 128));
  ctx.navigate("/tracks");
  await ui.findByText(track.title);
  expect(cover(ui, track.title)).toBe(picture(3, 128));
});

test("an album and its player show the cover", async () => {
  const page = { ...album(4), discs: [{ number: 1, tracks: [track] }] };
  const { el, ui } = open("/album/" + page.id, {
    ["GET /api/music/v1/albums/" + page.id]: page,
  });
  await ui.findByRole("heading", { name: "Album 4" });
  const large = el.querySelector("img");
  expect(large?.src.split("#")[1]).toBe(picture(4, 600));
  // Its title is beside it and is not read out twice.
  expect(ui.queryByRole("img")).toBeNull();
  // The tracks of one album would all repeat it.
  expect(cover(ui, track.title)).toBeUndefined();
  expect(await axeViolations(el)).toEqual([]);

  await userEvent.click(ui.getByRole("button", { name: "Play album" }));
  const player = ui.getByRole("region", { name: "Player" });
  expect(player.querySelector("img")?.src.split("#")[1]).toBe(picture(4, 128));
  expect(el.scrollWidth).toBeLessThanOrEqual(el.clientWidth);
});

test("3,000 albums load while somebody scrolls, and no sooner", async () => {
  const { ctx, el, ui } = open("/albums", shelf(3000));
  await ui.findByText("Album 1");
  await new Promise((resolve) => setTimeout(resolve, 200));
  expect(lists(ctx).length).toBeLessThanOrEqual(2);

  await vi.waitFor(
    () => {
      el.querySelector(".view")?.scrollTo(0, 1e6);
      expect(tiles(el)).toBeGreaterThanOrEqual(500);
    },
    { timeout: 25_000, interval: 20 },
  );
  await new Promise((resolve) => setTimeout(resolve, 500));
  expect(lists(ctx).length).toBeLessThanOrEqual(12);
}, 30_000);

test("the next page comes also when a busy browser reports late", async () => {
  // It then reports several changes at once, and the button never leaves its sight.
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      readonly report: (seen: object[]) => void;
      constructor(report: (seen: object[]) => void) {
        this.report = report;
      }
      observe() {
        this.report([{ isIntersecting: false }, { isIntersecting: true }]);
      }
      disconnect() {
        return undefined;
      }
    },
  );
  try {
    const { ctx, ui } = open("/albums", shelf(150));
    await ui.findByText("Album 150");
    expect(lists(ctx)).toHaveLength(3);
    expect(ui.queryByText("Show more")).toBeNull();
  } finally {
    vi.unstubAllGlobals();
  }
});

test("a next page that fails keeps the albums and waits for a click", async () => {
  let broken = true;
  const { ctx, el, ui } = open(
    "/albums",
    shelf(100, (path) =>
      broken && path.includes("cursor") ? refused(503) : undefined,
    ),
  );
  await ui.findByText("Album 1");
  el.querySelector(".view")?.scrollTo(0, 1e6);
  await ui.findByText("Couldn’t load more.");
  await new Promise((resolve) => setTimeout(resolve, 200));
  expect(lists(ctx)).toHaveLength(2);
  expect(tiles(el)).toBe(50);
  broken = false;
  await userEvent.click(ui.getByRole("button", { name: "Show more" }));
  await ui.findByText("Album 100");
});

test("coming back keeps the albums and the place until the answer", async () => {
  let answer: () => Response | undefined = () => undefined;
  const { ctx, el, ui } = open(
    "/albums",
    shelf(100, () => answer()),
  );
  await ui.findByText("Album 1");
  const view = el.querySelector(".view");
  view?.scrollTo(0, 1e6);
  await ui.findByText("Album 100");
  view?.scrollTo(0, 2000);
  const back = async () => {
    const before = lists(ctx).length;
    window.dispatchEvent(new Event("focus"));
    expect(tiles(el)).toBe(100);
    await vi.waitFor(() => {
      expect(lists(ctx).length).toBeGreaterThan(before);
    });
    await new Promise((resolve) => setTimeout(resolve, 100));
  };
  await back();
  expect(lists(ctx).at(-1)).toBe(LIST + "?limit=200");
  expect(tiles(el)).toBe(100);
  expect(view?.scrollTop).toBe(2000);

  // Nothing was refused, so nothing goes.
  answer = () => refused(503);
  await back();
  expect(tiles(el)).toBe(100);

  answer = () => refused(403);
  await back();
  expect(tiles(el)).toBe(0);
  await ui.findByText("Not found");
});

test("new covers come into an open list by themselves, and it stays where it is", async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  let drawn = false;
  const { ctx, el, ui } = open("/albums", {
    [LIST]: () =>
      Response.json({
        items: Array.from({ length: 50 }, (_, n) => ({
          ...album(n + 1),
          artwork: drawn ? id("artwork", 9) : null,
        })),
        next_cursor: null,
      }),
  });
  await ui.findByText("Album 1");
  expect(cover(ui, "Album 2")).toBeNull();
  const view = el.querySelector(".view");
  view?.scrollTo(0, 300);
  const before = lists(ctx).length;

  drawn = true;
  const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true);
  vi.advanceTimersByTime(60_000);
  expect(lists(ctx)).toHaveLength(before);

  hidden.mockRestore();
  vi.advanceTimersByTime(60_000);
  await vi.waitFor(() => {
    expect(cover(ui, "Album 2")).toBe(picture(9, 300));
  });
  expect(lists(ctx)).toHaveLength(before + 1);
  expect(view?.scrollTop).toBe(300);
});

test("an empty library fills by itself without showing that it loads", async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  let items: unknown[] = [];
  let answer: (() => void) | undefined;
  const { ctx, el, ui } = open("/albums", {
    [LIST]: async () => {
      if (items.length) await new Promise<void>((done) => (answer = done));
      return Response.json({ items, next_cursor: null });
    },
  });
  await vi.waitFor(() => {
    expect(lists(ctx)).toHaveLength(1);
    ui.getByText(/^No albums/);
  });
  const before = el.innerHTML;
  items = [album(1)];
  (ctx.window as { state: string }).state = "minimized";
  vi.advanceTimersByTime(60_000);
  expect(lists(ctx)).toHaveLength(1);

  (ctx.window as { state: string }).state = "normal";
  vi.advanceTimersByTime(60_000);
  await vi.waitFor(() => {
    expect(answer).toBeDefined();
  });
  expect(el.innerHTML).toBe(before);
  answer?.();
  await ui.findByText("Album 1");
});

test("an answer that takes longer than the next look is still shown", async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  const answers: (() => void)[] = [];
  let slow = false;
  const { ctx, ui } = open("/albums", {
    [LIST]: async () => {
      if (slow) await new Promise<void>((done) => answers.push(done));
      return Response.json({
        items: [album(1), ...(slow ? [album(2)] : [])],
        next_cursor: null,
      });
    },
  });
  await ui.findByText("Album 1");
  slow = true;
  const before = lists(ctx).length;
  vi.advanceTimersByTime(60_000);
  await vi.waitFor(() => {
    expect(answers).toHaveLength(1);
  });

  // The answer comes after 90 seconds, and the list is not asked for again before.
  vi.advanceTimersByTime(90_000);
  expect(lists(ctx)).toHaveLength(before + 1);
  answers[0]?.();
  await ui.findByText("Album 2");

  vi.advanceTimersByTime(60_000);
  expect(lists(ctx)).toHaveLength(before + 2);
  // Somebody who comes back does not wait for that one.
  window.dispatchEvent(new Event("focus"));
  expect(lists(ctx)).toHaveLength(before + 3);
  answers[1]?.();
  vi.advanceTimersByTime(60_000);
  expect(lists(ctx)).toHaveLength(before + 3);
});

test("a page that failed stays as it is until somebody asks again", async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  const { ctx, ui } = open("/albums", { [LIST]: () => refused(404) });
  await ui.findByText("Not found");
  vi.advanceTimersByTime(60_000);
  expect(lists(ctx)).toHaveLength(1);
});

/** Scrolls to the 100th of 150 and opens it; answers where the list stood. */
async function openFar({ el, ui }: ReturnType<typeof open>, name: string) {
  const view = el.querySelector(".view");
  if (!view) throw new Error("no view");
  await vi.waitFor(() => {
    view.scrollTo(0, 1e6);
    expect(ui.queryByText(name)).not.toBeNull();
  }, 5000);
  const row = ui.getByText(name);
  row.scrollIntoView({ block: "center" });
  const top = view.scrollTop;
  expect(top).toBeGreaterThan(1000);
  await userEvent.click(row);
  await ui.findByRole("heading", { name });
  return { view, top };
}

test.each([
  ["albums", "Album 100"],
  ["artists", "Artist 100"],
  ["tracks", "Track 100"],
])("back to the %s keeps the place", async (list, name) => {
  const kind = list.slice(0, -1);
  const one = (n: number) => {
    const label = name.replace("100", String(n));
    return { id: id(kind, n), title: label, name: label, artwork: null };
  };
  const path = "GET /api/music/v1/" + list;
  const api: Api = { [path + "/" + id(kind, 100)]: one(100) };
  let gone = false;
  const answer = (search: string, from: number, count: number) => {
    const end = from + count;
    api[path + search] = () =>
      gone
        ? refused(403)
        : Response.json({
            items: Array.from({ length: count }, (_, n) => one(from + n + 1)),
            next_cursor: end < 150 ? String(end) : null,
          });
  };
  answer("", 0, 50);
  answer("?cursor=50", 50, 50);
  answer("?cursor=100", 100, 50);
  answer("?limit=200", 0, 150);
  const app = open("/" + list, api);
  const { ctx, el, ui } = app;
  await ui.findByText(name.replace("100", "1"));
  const { view, top } = await openFar(app, name);

  ctx.navigate("/" + list);
  await vi.waitFor(() => {
    expect(view.scrollTop).toBe(top);
  });
  expect(document.activeElement).toBe(ui.getByText(name).closest("button"));
  // The server is asked again, and its answer moves nothing.
  await vi.waitFor(() => {
    expect(ctx.calls.api.at(-1)).toBe(path + "?limit=200");
  });
  await new Promise((resolve) => setTimeout(resolve, 100));
  expect(view.scrollTop).toBe(top);

  // What the server refuses meanwhile does not stay.
  await userEvent.click(ui.getByText(name));
  await ui.findByRole("heading", { name });
  gone = true;
  ctx.navigate("/" + list);
  await ui.findByText("Not found");
  expect(el.querySelector("[data-item]")).toBeNull();
});

test("another search for tracks starts at the top", async () => {
  const many = Array.from({ length: 60 }, (_, n) => ({
    id: id("track", n + 1),
    title: `Track ${String(n + 1)}`,
  }));
  const { ctx, el, ui } = open("/tracks", {
    "GET /api/music/v1/tracks": { items: many },
    "GET /api/music/v1/tracks?q=x": { items: many },
  });
  await ui.findByText("Track 60");
  el.querySelector(".view")?.scrollTo(0, 1500);
  ctx.navigate("/tracks?q=x");
  await vi.waitFor(() => {
    expect(ctx.calls.api).toContain("GET /api/music/v1/tracks?q=x");
  });
  await ui.findByText("Track 60");
  expect(el.querySelector(".view")?.scrollTop).toBe(0);
});
