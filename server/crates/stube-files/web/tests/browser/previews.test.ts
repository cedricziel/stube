/**
 * Previews in the list and grid (spec `files-previews`): a folder that mixes pictures,
 * documents and a picture without a preview, at phone width and wide. Nothing moves when
 * the previews arrive.
 */
import { waitFor } from "@testing-library/dom";
import { afterEach, expect, it } from "vitest";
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
  folderId,
  node,
  problem,
} from "../../test/fixtures.ts";

const picture = (n: number, name: string) =>
  node(fileId(n), name, { media_type: "image/jpeg", size: 2_400_000 });
const PICTURES = [
  picture(1, "Garden.jpg"),
  picture(2, "Harbour at dusk.jpg"),
  picture(3, "IMG_4012.jpg"),
];
const BROKEN = picture(4, "Scan without a preview.jpg");
const ITEMS = [
  node(folderId(5), "Holiday"),
  ...PICTURES,
  BROKEN,
  node(fileId(6), "Insurance.pdf", {
    media_type: "application/pdf",
    size: 480_000,
  }),
  node(fileId(7), "Shopping.txt", { media_type: "text/plain", size: 300 }),
];

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

/** A wide picture, so that a preview which did not fill its place would show. */
async function webp(hue: number): Promise<Blob> {
  const canvas = new OffscreenCanvas(256, 160);
  const draw = canvas.getContext("2d");
  if (!draw) throw new Error("no canvas");
  draw.fillStyle = `hsl(${String(hue)} 60% 70%)`;
  draw.fillRect(0, 0, 256, 160);
  draw.fillStyle = `hsl(${String(hue + 130)} 45% 35%)`;
  draw.beginPath();
  draw.moveTo(0, 160);
  draw.lineTo(90, 60);
  draw.lineTo(256, 160);
  draw.fill();
  return canvas.convertToBlob({ type: "image/webp" });
}

it.each([
  ["list", 390],
  ["list", 1440],
  ["grid", 390],
  ["grid", 1440],
])(
  "previews_replace_icons_in_the_%s_at_%i_px_without_moving_anything",
  async (view, width) => {
    await page.viewport(width, 844);
    const images = await Promise.all([20, 200, 100].map(webp));
    // The server is still making them until the test says so.
    let ready = false;
    const previews = Object.fromEntries(
      [...PICTURES, BROKEN].map((item, i) => [
        `GET /api/files/v1/files/${pathId(item.id)}/thumbnail?v=1`,
        (): Response => {
          const image = images[i];
          if (!image) return problem(404, "urn:stube:problem:files:no-preview");
          if (!ready)
            return new Response(null, {
              status: 202,
              headers: { "retry-after": "1" },
            });
          return new Response(image, {
            headers: { "content-type": "image/webp" },
          });
        },
      ]),
    );
    localStorage.clear();
    const el = document.createElement("div");
    el.style.height = "700px";
    document.body.append(el);
    const ctx = filesContext({
      route: `/folder/${HOME}`,
      api: {
        ...SPACES,
        ...folder(node(HOME, ""), ITEMS),
        [SETTINGS]: { household: {}, account: { default_view: view } },
        ...previews,
      },
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());
    await waitFor(() => {
      if (!el.querySelector(`.items.${view} [data-node="${BROKEN.id}"]`))
        throw new Error("no rows");
    });
    const boxes = () =>
      [
        ...el.querySelectorAll<HTMLElement>(
          "[data-node], [data-node] .name, [data-node] .badge, [data-node] .glyph",
        ),
      ].map((each) => {
        const { x, y, width: w, height: h } = each.getBoundingClientRect();
        return [x, y, w, h].map(Math.round).join(" ");
      });
    const before = boxes();

    ready = true;
    await waitFor(
      () => {
        expect(el.querySelectorAll("[data-node] img")).toHaveLength(3);
      },
      { timeout: 4000 },
    );
    await Promise.all(
      [...el.querySelectorAll<HTMLImageElement>("[data-node] img")].map((img) =>
        img.decode(),
      ),
    );

    expect(boxes()).toEqual(before);
    expect(el.querySelector(`[data-node="${BROKEN.id}"] img`)).toBeNull();
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
    for (const item of PICTURES) {
      const row = el.querySelector(`[data-node="${item.id}"]`);
      const type = row?.querySelector(".type")?.getBoundingClientRect();
      const image = row?.querySelector("img")?.getBoundingClientRect();
      const name = row?.querySelector(".name")?.getBoundingClientRect();
      if (!type || !image || !name) throw new Error("no type on the picture");
      const hidden = (image.right - type.left) * (image.bottom - type.top);
      expect(hidden / (image.width * image.height)).toBeLessThan(0.2);
      expect(
        view === "list" ? type.right <= name.left : type.bottom <= name.top,
      ).toBe(true);
    }
  },
);
