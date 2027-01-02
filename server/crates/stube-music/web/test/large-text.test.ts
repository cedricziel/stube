import "../../../../../web/packages/tokens/dist/tokens.css";
import type { MountHandle } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { within } from "@testing-library/dom";
import { afterEach, describe, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { largeText } from "../../../../../web/packages/ui/test/large-text.ts";
import { mount } from "../src/index.ts";
import { axeViolations } from "./axe.ts";
import { silence } from "./silence.ts";

const id = (kind: string, n: number) =>
  `stube:music:${kind}:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b1${String(n)}`;
const artist = { id: id("artist", 1), name: "Die Küstenkapelle" };
const album = (n: number, title: string) => ({
  id: id("album", n),
  title,
  year: 2019,
  artwork: null,
});
const first = album(1, "Lieder vom Meer");
const albums = [first, album(2, "Weihnachtsliedersammlung")];
const track = {
  id: id("track", 1),
  title: "Abendstimmung am Wasser",
  artists: [artist],
  album: first,
};

let handle: MountHandle | undefined;
let frame: HTMLElement | undefined;
afterEach(async () => {
  await handle?.unmount();
  handle = undefined;
  frame?.remove();
  largeText(1);
  document.documentElement.style.removeProperty("font-size");
  document.documentElement.style.removeProperty("--font-sans");
  await page.viewport(360, 740);
});

/** Music in a window of this size, in a browser whose text is `scale` times the usual. */
async function open(
  route: string,
  { width = 320, height = 640, scale = 2, font = "" } = {},
) {
  await page.viewport(width, height);
  document.documentElement.style.fontSize = `${String(16 * scale)}px`;
  if (font) document.documentElement.style.setProperty("--font-sans", font);
  largeText(scale);
  const ctx = createTestContext({
    route,
    module: { id: "music", version: "1" },
    session: { locale: "de" },
    api: {
      "GET /api/music/v1/albums": { items: albums },
      ["GET /api/music/v1/albums/" + first.id]: {
        ...first,
        discs: [{ number: 1, tracks: [track] }],
      },
      "GET /api/music/v1/tracks": { items: [track] },
    },
  });
  const clip = silence(20);
  (ctx.api as { mediaUrl(path: string): string }).mediaUrl = () => clip;
  const el = document.createElement("div");
  frame = document.createElement("div");
  frame.style.cssText = `position:fixed;inset:0 auto auto 0;width:${String(width)}px;height:${String(height)}px`;
  frame.append(el);
  document.body.append(frame);
  handle = await mount(el, ctx);
  return { el, ui: within(el) };
}
const box = (element: Element) => element.getBoundingClientRect();
function part(el: Element, selector: string): HTMLElement {
  const found = el.querySelector<HTMLElement>(selector);
  if (!found) throw new Error("no " + selector);
  return found;
}
const noSidewaysScrolling = (el: Element) => {
  const view = part(el, ".view");
  expect(view.scrollWidth).toBeLessThanOrEqual(view.clientWidth);
};
const whole = (element: HTMLElement) => {
  expect(element.scrollWidth).toBeLessThanOrEqual(element.clientWidth);
};

describe.each(["", 'Verdana, "DejaVu Sans"'])("large text %s", (font) => {
  test.each([320, 390, 880, 1280])(
    "an album's whole name shows at %i px",
    async (width) => {
      const { el, ui } = await open("/albums", { width, font });
      for (const { title } of albums) {
        const name = await ui.findByText(title);
        await vi.waitFor(() => {
          whole(name);
        });
        expect(box(name).right).toBeLessThanOrEqual(width);
      }
      noSidewaysScrolling(el);
      expect(await axeViolations(el)).toEqual([]);
    },
  );

  test("the player leaves room for the list, with its buttons in sight", async () => {
    const height = 480;
    const { el, ui } = await open("/tracks", { height, font });
    await userEvent.click(await ui.findByRole("button", { name: /abspielen/ }));
    const player = await ui.findByRole("region", { name: "Player" });
    expect(box(part(el, ".view")).height).toBeGreaterThanOrEqual(height * 0.4);
    const inside = within(player);
    for (const control of [
      inside.getByRole("button", { name: "Vorheriger Titel" }),
      inside.getByRole("button", { name: "Nächster Titel" }),
      inside.getByRole("slider", { name: "Stelle im Titel" }),
    ]) {
      expect(box(control).top).toBeGreaterThanOrEqual(box(player).top);
      expect(box(control).bottom).toBeLessThanOrEqual(height);
    }
    // The title is a scroll away.
    const title = part(player, ".title");
    title.scrollIntoView({ block: "nearest" });
    expect(box(title).top).toBeGreaterThanOrEqual(box(player).top);
    whole(player);
    noSidewaysScrolling(el);
  });

  test("a track's row gives its width to the words", async () => {
    const { el, ui } = await open("/tracks", { font });
    const title = await ui.findByText(track.title);
    expect(box(title).width).toBeGreaterThanOrEqual(180);
    noSidewaysScrolling(el);
  });
});

test("the search field has a line of its own with large text", async () => {
  const { ui } = await open("/tracks");
  await userEvent.click(ui.getByRole("button", { name: "Titel suchen" }));
  const field = await ui.findByRole("searchbox");
  const find = ui.getByRole("button", { name: "Suchen" });
  expect(box(field).width).toBeGreaterThanOrEqual(280);
  expect(box(find).top).toBeGreaterThanOrEqual(box(field).bottom);
  const close = ui.getByRole("button", { name: "Suche schließen" });
  expect(box(field).top).toBeGreaterThanOrEqual(box(close).bottom);
});

test("a window of 880 px keeps the volume with large text", async () => {
  const { ui } = await open("/tracks", { width: 880, height: 600 });
  await userEvent.click(await ui.findByRole("button", { name: /abspielen/ }));
  await ui.findByRole("slider", { name: "Lautstärke" });
});

test("at the usual size nothing moves", async () => {
  const { el, ui } = await open("/tracks", { scale: 1 });
  await ui.findByText(track.title);
  await userEvent.click(ui.getByRole("button", { name: "Titel suchen" }));
  const field = await ui.findByRole("searchbox");
  const find = ui.getByRole("button", { name: "Suchen" });
  expect(box(find).top).toBeLessThan(box(field).bottom);
  expect(part(el, ".small").offsetWidth).toBe(40);
  await userEvent.click(ui.getByRole("button", { name: /abspielen/ }));
  const player = await ui.findByRole("region", { name: "Player" });
  const title = part(player, ".title");
  const slider = within(player).getByRole("slider", {
    name: "Stelle im Titel",
  });
  expect(box(title).bottom).toBeLessThanOrEqual(box(slider).top);
  expect(
    within(player).queryByRole("slider", { name: "Lautstärke" }),
  ).toBeNull();
});

test("albums stand two beside each other at the usual size", async () => {
  const { ui } = await open("/albums", { scale: 1 });
  const [one, two] = [
    await ui.findByText("Lieder vom Meer"),
    ui.getByText("Weihnachtsliedersammlung"),
  ];
  expect(box(one).top).toBe(box(two).top);
  expect(getComputedStyle(two).whiteSpace).toBe("nowrap");
});
