import { SvelteSet } from "svelte/reactivity";
import { render } from "@testing-library/svelte";
import { expect, it } from "vitest";
import { page } from "vitest/browser";
import type { ApiAccess } from "@stube/sdk";
import { rgbaToThumbHash } from "thumbhash";
import PhotoTile from "../../src/PhotoTile.svelte";
import "../../../../../../web/packages/tokens/dist/tokens.css";

/** A red picture as the server would hash it. */
const red = btoa(
  String.fromCharCode(
    ...rgbaToThumbHash(
      32,
      32,
      Uint8Array.from({ length: 32 * 32 * 4 }, (_, i) =>
        i % 4 === 1 || i % 4 === 2 ? 0 : 255,
      ),
    ),
  ),
);

/** The colour of one pixel of what is drawn in `element`. */
async function pixel(
  element: HTMLElement,
  x: number,
  y: number,
): Promise<number[]> {
  const shot = await page.screenshot({ element, save: false });
  const image = new Image();
  image.src = `data:image/png;base64,${shot}`;
  await image.decode();
  const scale = image.width / element.getBoundingClientRect().width;
  const canvas = new OffscreenCanvas(image.width, image.height);
  const context = canvas.getContext("2d");
  if (!context) throw new Error("no canvas");
  context.drawImage(image, 0, 0);
  return [
    ...context.getImageData(Math.round(x * scale), Math.round(y * scale), 1, 1)
      .data,
  ].slice(0, 3);
}

/** A tile with a red placeholder at 50…150 × 20…110 of a white box, showing `source` as its thumbnail. */
function tile(source: string): HTMLElement {
  const container = document.createElement("div");
  container.style.cssText =
    "position:relative;width:200px;height:140px;background:rgb(255,255,255)";
  document.body.replaceChildren(container);
  render(PhotoTile, {
    target: container,
    props: {
      asset: {
        id: "stube:photos:asset:00000000-0000-7000-8000-000000000001",
        taken_local: "2026-07-12 10:00:00.0",
        w: 32,
        h: 32,
        kind: "photo",
        favourite: false,
        archived: false,
        has_motion: false,
        thumbhash: red,
        thumb_v: "1",
      },
      api: {
        fetch: () => new Promise(() => undefined),
        mediaUrl: () => source,
      } as ApiAccess,
      failed: new SvelteSet<string>(),
      top: 20,
      left: 25,
      width: 50,
      height: 90,
      corners: "0",
    },
  });
  return container;
}

const settle = async (container: HTMLElement): Promise<void> => {
  for (const image of container.querySelectorAll("img")) await image.decode();
};

it("the_blurred_placeholder_stays_inside_its_tile", async () => {
  // A thumbnail that is still on its way: nothing is drawn of it, and the tile has not heard of its arrival.
  const swallow = (event: Event): void => {
    event.stopPropagation();
  };
  document.addEventListener("load", swallow, true);
  const container = tile(
    "data:image/gif;base64,R0lGODlhAQABAIAAAP///wAAACH5BAEAAAAALAAAAAABAAEAAAICRAEAOw==",
  );
  await settle(container);

  const [r, g] = await pixel(container, 100, 60);
  expect(r).toBeGreaterThan(200);
  expect(g).toBeLessThan(100);
  // Just outside each side of the tile.
  for (const [x, y] of [
    [48, 60],
    [152, 60],
    [100, 18],
    [100, 112],
  ] as const)
    expect(await pixel(container, x, y), `${String(x)},${String(y)}`).toEqual([
      255, 255, 255,
    ]);
  // Only now: the load event can come after decode() resolved.
  document.removeEventListener("load", swallow, true);
});

it("a_thumbnail_that_arrived_does_not_show_its_blurred_copy_through", async () => {
  const canvas = document.createElement("canvas");
  canvas.width = 32;
  canvas.height = 32;
  const paint = canvas.getContext("2d");
  if (!paint) throw new Error("no canvas");
  paint.fillStyle = "rgb(0 0 255 / 0.5)";
  paint.fillRect(0, 0, 32, 32);
  const container = tile(canvas.toDataURL("image/png"));
  await settle(container);

  // Half blue over the plain surface, which has green in it; the red placeholder has none.
  await expect
    .poll(async () => (await pixel(container, 100, 60))[1])
    .toBeGreaterThan(90);
});
