/** What shows through a picture with transparent parts, and around one without, in the evening. */
import { waitFor } from "@testing-library/dom";
import { afterEach, beforeEach, expect, it } from "vitest";
import { page } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { pathId } from "../../src/api.ts";
import { mount } from "../../test/mount.ts";
import {
  HOME,
  SETTINGS,
  SPACES,
  fileId,
  filesContext,
  folder,
  node,
  pathPath,
} from "../../test/fixtures.ts";

const SCAN = node(fileId(1), "Scan.png", { media_type: "image/png" });
const NIGHT = node(fileId(2), "Night.png", { media_type: "image/png" });

/** A black and a white bar on nothing, or a picture that is black all over. */
async function drawing(ground: "clear" | "black"): Promise<Blob> {
  const canvas = new OffscreenCanvas(256, 160);
  const draw = canvas.getContext("2d");
  if (!draw) throw new Error("no canvas");
  if (ground === "black") draw.fillRect(0, 0, 256, 160);
  else {
    draw.fillRect(0, 70, 256, 20);
    draw.fillStyle = "white";
    draw.fillRect(0, 120, 256, 20);
  }
  return canvas.convertToBlob({ type: "image/png" });
}

const cleanup: (() => unknown)[] = [];
beforeEach(async () => {
  await page.viewport(800, 700);
  document.documentElement.setAttribute("data-theme", "dark");
  document.body.style.cssText = "margin: 0; background: var(--surface)";
});
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.documentElement.removeAttribute("data-theme");
  document.body.removeAttribute("style");
  document.body.replaceChildren();
});

async function open(route: string, view: string): Promise<HTMLElement> {
  const images = [await drawing("clear"), await drawing("black")];
  localStorage.clear();
  const el = document.createElement("div");
  // Between whole pixels, where the edge of a ground would show beside its picture.
  el.style.cssText = "height: 600.4px; width: 780.3px; margin: 0.4px";
  document.body.append(el);
  const answers: Record<string, unknown> = {};
  for (const [i, item] of [SCAN, NIGHT].entries()) {
    const image = (): Response =>
      new Response(images[i], { headers: { "content-type": "image/png" } });
    const id = pathId(item.id);
    answers[`GET /api/files/v1/nodes/${id}`] = item;
    answers[pathPath(item.id)] = { items: [] };
    answers[`GET /api/files/v1/files/${id}/thumbnail?v=1`] = image;
    answers[`GET /api/files/v1/files/${id}/content?disposition=inline`] = image;
  }
  const ctx = filesContext({
    route,
    api: {
      ...SPACES,
      ...folder(node(HOME, ""), [SCAN, NIGHT]),
      [SETTINGS]: { household: {}, account: { default_view: view } },
      ...answers,
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return el;
}

/** What is drawn on the screen, as the red, green, blue and alpha of each pixel. */
async function drawn(): Promise<ImageData> {
  const shot = new Image();
  const taken: string = await page.screenshot({
    element: document.body,
    save: false,
  });
  shot.src = `data:image/png;base64,${taken}`;
  await shot.decode();
  const canvas = new OffscreenCanvas(shot.width, shot.height);
  const context = canvas.getContext("2d");
  if (!context) throw new Error("no canvas");
  context.drawImage(shot, 0, 0);
  return context.getImageData(0, 0, shot.width, shot.height);
}

/** How well the black and the white bar stand out from what shows through the picture, as in WCAG. */
async function contrasts(
  image: HTMLImageElement,
): Promise<{ black: number; white: number }> {
  await image.decode();
  const { data, width } = await drawn();
  const body = document.body.getBoundingClientRect();
  const box = image.getBoundingClientRect();
  const scale = width / body.width;
  const light = (part: number): number => {
    const x = Math.round((box.left - body.left + box.width / 2) * scale);
    const y = Math.round((box.top - body.top + box.height * part) * scale);
    const at = (y * width + x) * 4;
    const [r = 0, g = 0, b = 0] = [...data.subarray(at, at + 3)].map((value) =>
      value <= 10
        ? value / 255 / 12.92
        : ((value / 255 + 0.055) / 1.055) ** 2.4,
    );
    return 0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05;
  };
  const ground = light(0.2);
  return { black: ground / light(0.5), white: light(0.8125) / ground };
}

/** By how much the ground changes any colour, of 255, around and in a picture without transparent parts. */
async function changeByGround(image: HTMLImageElement): Promise<number> {
  await image.decode();
  const withGround = (await drawn()).data;
  const style = document.createElement("style");
  style.textContent =
    "img, :has(> img)::before { background: none !important }";
  document.head.append(style);
  const without = (await drawn()).data;
  style.remove();
  return withGround.reduce(
    (most, value, at) => Math.max(most, Math.abs(value - (without[at] ?? 0))),
    0,
  );
}

/** A change of colour too small to see, as in a corner pixel that the rounding cuts. */
const UNSEEN = 16;

it.each(["list", "grid"])(
  "a_drawing_on_a_clear_ground_can_be_seen_in_the_%s",
  async (view) => {
    const el = await open(`/folder/${HOME}`, view);
    const image = (item: { id: string }): HTMLImageElement => {
      const found = el.querySelector<HTMLImageElement>(
        `.items.${view} [data-node="${item.id}"] img`,
      );
      if (!found) throw new Error("no preview");
      return found;
    };
    await waitFor(
      () => {
        image(SCAN);
        image(NIGHT);
      },
      { timeout: 4000 },
    );

    const { black, white } = await contrasts(image(SCAN));
    expect(black).toBeGreaterThanOrEqual(3);
    expect(white).toBeGreaterThanOrEqual(3);
    image(SCAN).closest("[data-node]")?.remove();
    expect(await changeByGround(image(NIGHT))).toBeLessThan(UNSEEN);
  },
);

it("a_drawing_on_a_clear_ground_can_be_seen_when_opened", async () => {
  const shown = async (item: { id: string }): Promise<HTMLImageElement> => {
    const el = await open(`/file/${item.id}`, "list");
    return waitFor(() => {
      const found = el.querySelector<HTMLImageElement>(`img[alt$=".png"]`);
      if (!found) throw new Error("no picture");
      return found;
    });
  };
  const { black, white } = await contrasts(await shown(SCAN));
  expect(black).toBeGreaterThanOrEqual(3);
  expect(white).toBeGreaterThanOrEqual(3);
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  const night = await shown(NIGHT);
  // As on a screen whose pixels are smaller than the page's.
  document.body.style.transform = "scale(0.83)";
  expect(await changeByGround(night)).toBeLessThan(UNSEEN);
});

it("black_lines_can_be_read_by_day_too", async () => {
  document.documentElement.setAttribute("data-theme", "light");
  const el = await open(`/file/${SCAN.id}`, "list");
  const image = await waitFor(() => {
    const found = el.querySelector<HTMLImageElement>('img[alt="Scan.png"]');
    if (!found) throw new Error("no picture");
    return found;
  });
  expect((await contrasts(image)).black).toBeGreaterThan(15);
  // The window's own ground shows through, as ever.
  expect(await changeByGround(image)).toBe(0);
});
