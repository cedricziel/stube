import { beforeAll, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { open } from "../albums-helpers.ts";
import { CLUSTERS, mapServer } from "../map-helpers.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

/** The map that the server ships, as it serves it. */
let world: unknown;
beforeAll(async () => {
  const packed = await (
    await fetch(
      new URL("../../../../stube-geo/data/world.geojson.gz", import.meta.url),
    )
  ).arrayBuffer();
  const zipped = new Uint8Array(packed)[0] === 0x1f;
  const body = new Response(packed).body;
  world = await new Response(
    zipped ? body?.pipeThrough(new DecompressionStream("gzip")) : body,
  ).json();
});

async function openMap(width = 1280, height = 800) {
  await page.viewport(width, height);
  const app = open("/map", { other: mapServer(undefined, world) });
  app.element.style.blockSize = `${String(height)}px`;
  const map = await screen.findByRole("application");
  const canvas = map.querySelector("canvas");
  if (!canvas) throw new Error("no canvas");
  const pixels = () =>
    canvas.getContext("2d")?.getImageData(0, 0, canvas.width, canvas.height)
      .data ?? new Uint8ClampedArray();
  /** How much of the canvas has the colour of this token. */
  const share = (token: string): number => {
    const probe = document.createElement("i");
    probe.style.color = `var(${token})`;
    map.append(probe);
    const [red, green, blue] = (
      getComputedStyle(probe).color.match(/\d+/g) ?? []
    ).map(Number);
    probe.remove();
    const data = pixels();
    let found = 0;
    for (let at = 0; at < data.length; at += 4)
      if (data[at] === red && data[at + 1] === green && data[at + 2] === blue)
        found += 1;
    return (found * 4) / data.length;
  };
  const middle = (name: string) => {
    const box = screen.getByRole("button", { name }).getBoundingClientRect();
    return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  };
  return { app, map, pixels, share, middle };
}
const MUNICH_NAME = "Munich, 1,234 photos";

describe("The map in a browser", () => {
  it("map_renders_and_moves_by_keyboard", async () => {
    const { app, map, pixels, share, middle } = await openMap();
    await waitFor(() => {
      expect(share("--surface-raised")).toBeGreaterThan(0.15);
    });
    expect(share("--surface-sunken")).toBeGreaterThan(0.3);

    const before = { at: middle(MUNICH_NAME), drawn: pixels() };
    map.focus();
    await userEvent.keyboard("{ArrowRight}");
    await waitFor(() => {
      expect(middle(MUNICH_NAME).x).toBeCloseTo(before.at.x - 96, 0);
    });
    expect(pixels()).not.toEqual(before.drawn);

    const wide = middle(MUNICH_NAME).x - middle("Italy, 20 photos").x;
    await userEvent.keyboard("+");
    await waitFor(() => {
      expect(middle(MUNICH_NAME).x - middle("Italy, 20 photos").x).toBeCloseTo(
        wide * 2,
        0,
      );
    });
    await waitFor(() => {
      expect(
        app.requests.filter((request) => request.startsWith(CLUSTERS)).length,
      ).toBeGreaterThan(2);
    });
  });

  it("drags_without_opening_the_picture_under_the_pointer", async () => {
    const { app, middle } = await openMap();
    const picture = screen.getByRole("button", { name: MUNICH_NAME });
    const from = middle(MUNICH_NAME);
    const point = (type: string, x: number, buttons: number) =>
      new PointerEvent(type, {
        bubbles: true,
        pointerId: 1,
        pointerType: "mouse",
        buttons,
        clientX: x,
        clientY: from.y,
      });

    picture.dispatchEvent(point("pointerdown", from.x, 1));
    // No pointer of the system is down, so there is none to capture.
    const map = screen.getByRole("application");
    map.setPointerCapture = () => undefined;
    picture.dispatchEvent(point("pointermove", from.x + 120, 1));
    picture.dispatchEvent(point("pointerup", from.x + 120, 0));
    picture.click();

    await waitFor(() => {
      expect(middle(MUNICH_NAME).x).toBeCloseTo(from.x + 120, 0);
    });
    expect(app.ctx.calls.navigate).toEqual([]);
  });

  it("zooms_with_the_wheel_around_the_pointer", async () => {
    const { map, middle } = await openMap();
    const at = middle(MUNICH_NAME);

    map.dispatchEvent(
      new WheelEvent("wheel", {
        bubbles: true,
        cancelable: true,
        deltaY: -300,
        clientX: at.x,
        clientY: at.y,
      }),
    );

    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Zoom out" })).toHaveProperty(
        "disabled",
        false,
      );
    });
    expect(middle(MUNICH_NAME).x).toBeCloseTo(at.x, 0);
    expect(middle(MUNICH_NAME).y).toBeCloseTo(at.y, 0);
  });

  it("shows_the_whole_world_on_a_phone", async () => {
    const { middle } = await openMap(390, 844);

    for (const name of [MUNICH_NAME, "Italy, 20 photos", "Sydney, 1 photo"]) {
      const { x } = middle(name);
      expect(x).toBeGreaterThan(0);
      expect(x).toBeLessThan(390);
    }
    const tabs = screen.getByRole("navigation", { name: "Photos sections" });
    expect(tabs.getBoundingClientRect().right).toBeLessThanOrEqual(390);
  });
});
