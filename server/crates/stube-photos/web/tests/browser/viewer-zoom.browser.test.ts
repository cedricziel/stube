import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { viewerStatus } from "../status.ts";

const assetId = (n: number) =>
  `00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const photos = (w: number, h: number) =>
  [1, 2].map((n) => ({
    id: `stube:photos:asset:${assetId(n)}`,
    taken_local: `2026-07-12T10:00:0${String(n)}`,
    w,
    h,
    kind: "photo",
    favourite: false,
    thumbhash: null,
    thumb_v: "v1",
  }));

const mounted: (() => void)[] = [];
const urls: string[] = [];

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  for (const url of urls.splice(0)) URL.revokeObjectURL(url);
  document.body.replaceChildren();
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

/** A solid-colour PNG of the given size, as an object URL. */
async function png(
  width: number,
  height: number,
  colour: string,
): Promise<string> {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const paint = present(canvas.getContext("2d"));
  paint.fillStyle = colour;
  paint.fillRect(0, 0, width, height);
  const blob = await new Promise<Blob | null>((resolve) => {
    canvas.toBlob(resolve, "image/png");
  });
  const url = URL.createObjectURL(present(blob));
  urls.push(url);
  return url;
}

/**
 * Mounts the timeline with `original` served for every `/original` and a small preview for
 * the rest, then opens the first photo with the keyboard.
 */
async function openPhoto(
  original: string,
  size: [number, number] = [1600, 1200],
  fetched: string[] = [],
) {
  const items = photos(...size);
  const preview = await png(80, 60, "#c33");
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.api.mediaUrl = (path) =>
    new URL(path, location.origin).pathname.endsWith("/original")
      ? original
      : preview;
  ctx.api.fetch = (path) => {
    const { pathname } = new URL(path, location.origin);
    fetched.push(pathname);
    if (pathname.startsWith("/api/photos/v1/assets/"))
      return Promise.resolve(
        json(
          {
            id: `stube:photos:asset:${pathname.split("/").pop() ?? ""}`,
            kind: "photo",
            file_name: "IMG_1.jpg",
            taken_local: "2026-07-12 10:00:01.0",
            tz_offset_min: 0,
            sources: { taken: "exif" },
            camera: {},
            width: size[0],
            height: size[1],
            duration_ms: null,
          },
          '"d"',
        ),
      );
    return Promise.resolve(
      pathname === "/api/photos/v1/timeline/buckets"
        ? json(
            { buckets: [{ key: "2026-07", count: items.length, etag: '"b"' }] },
            '"list"',
          )
        : json({ items }, '"c"'),
    );
  };
  const handle = mount(element, ctx);
  mounted.push(() => {
    void handle.unmount();
  });
  const listbox = await screen.findByRole("listbox", {
    name: "Photo timeline",
  });
  await waitFor(() => {
    expect(listbox.querySelectorAll('[role="option"]')).toHaveLength(2);
  });
  listbox.focus();
  await userEvent.keyboard("{ArrowRight}{Enter}");
  const dialog = await screen.findByRole("dialog");
  expect(dialog.textContent).toContain("1 of 2 loaded");
  return {
    listbox,
    dialog,
    zoom: () => screen.getByRole("button", { name: "Zoom" }),
  };
}

/** Tabs, at most `limit` times, until `target` has focus; returns how many presses it took. */
async function tabTo(target: Element, limit = 10): Promise<number> {
  for (let presses = 1; presses <= limit; presses++) {
    await userEvent.tab();
    if (document.activeElement === target) return presses;
  }
  throw new Error("Tab never reached the element");
}

/** Zooms into a 4000 × 3000 original and returns the focused-able scrolling region. */
async function openZoomed() {
  const opened = await openPhoto(await png(4000, 3000, "#36c"), [4000, 3000]);
  await userEvent.click(opened.zoom());
  const region = await waitFor(() => {
    const found = present(
      opened.dialog.querySelector<HTMLElement>(".canvas.actual"),
    );
    expect(
      present(found.querySelector<HTMLImageElement>("img.original")).hidden,
    ).toBe(false);
    return found;
  });
  return { ...opened, region };
}

describe("Photos zoom in a real browser", () => {
  it("zoom_shows_decodable_original_at_actual_size", async () => {
    const { dialog, zoom } = await openPhoto(await png(1600, 1200, "#36c"));
    expect(dialog.querySelector("img.original")).toBeNull();

    await userEvent.click(zoom());

    const original = await waitFor(() => {
      const image = present(
        dialog.querySelector<HTMLImageElement>("img.original"),
      );
      expect(image.hidden).toBe(false);
      return image;
    });
    expect(original.naturalWidth).toBe(1600);
    expect(original.getBoundingClientRect().width).toBe(1600);
    expect(dialog.querySelector("img.preview")).toBeNull();
    const canvas = present(dialog.querySelector<HTMLElement>(".canvas"));
    expect(canvas.scrollWidth).toBeGreaterThan(canvas.clientWidth);
    expect(zoom().getAttribute("aria-pressed")).toBe("true");
  });

  it("undecodable_original_falls_back_to_preview", async () => {
    const heic = URL.createObjectURL(
      new Blob(
        [new Uint8Array([0, 0, 0, 24, 102, 116, 121, 112, 104, 101, 105, 99])],
        {
          type: "image/heic",
        },
      ),
    );
    urls.push(heic);
    const page = location.href;
    const { dialog, zoom } = await openPhoto(heic);

    await userEvent.click(zoom());

    await waitFor(() => {
      expect(viewerStatus().textContent).toContain(
        "The original can't be shown here",
      );
    });
    expect(dialog.querySelector("img.original")).toBeNull();
    expect(dialog.querySelector("img.preview")).not.toBeNull();
    expect(location.href).toBe(page);
    expect(document.querySelector("[download]")).toBeNull();
    expect(screen.getByRole("dialog")).toBe(dialog);
  });

  it("arrows_and_escape_still_work_when_zoomed", async () => {
    const { listbox, dialog, zoom } = await openPhoto(
      await png(1600, 1200, "#36c"),
    );
    await userEvent.click(zoom());
    await waitFor(() => {
      expect(
        present(dialog.querySelector<HTMLImageElement>("img.original")).hidden,
      ).toBe(false);
    });

    await userEvent.keyboard("{ArrowRight}");

    expect(dialog.textContent).toContain("2 of 2 loaded");
    expect(dialog.querySelector("img.original")).toBeNull();
    expect(zoom().getAttribute("aria-pressed")).toBe("false");
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(document.activeElement).toBe(listbox);
  });
});

describe("Photos zoom keyboard and revalidation in a real browser", () => {
  it("keyboard_pans_actual_size_photo", async () => {
    const { listbox, dialog, region } = await openZoomed();
    expect(region.scrollWidth).toBeGreaterThan(region.clientWidth);
    expect(region.scrollTop).toBe(0);
    expect(region.scrollLeft).toBe(0);

    const presses = await tabTo(region);
    expect(presses).toBeGreaterThanOrEqual(1);
    await userEvent.keyboard("{ArrowRight}{ArrowDown}");

    await waitFor(() => {
      expect(region.scrollLeft).toBeGreaterThan(0);
      expect(region.scrollTop).toBeGreaterThan(0);
    });
    expect(dialog.textContent).toContain("1 of 2 loaded");

    await userEvent.tab({ shift: true });
    expect(dialog.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).not.toBe(region);
    await userEvent.keyboard("{ArrowRight}");
    expect(dialog.textContent).toContain("2 of 2 loaded");
    expect(dialog.querySelector("img.original")).toBeNull();
    expect(dialog.querySelector(".canvas.actual")).toBeNull();

    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(document.activeElement).toBe(listbox);
  });

  it("unzoom_from_focused_region_keeps_focus_in_dialog", async () => {
    const { dialog, region, zoom } = await openZoomed();
    await tabTo(region);

    await userEvent.keyboard("-");

    await waitFor(() => {
      expect(dialog.querySelector("img.original")).toBeNull();
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(dialog);
    });
    expect(zoom().getAttribute("aria-pressed")).toBe("false");
  });

  it("refresh_does_not_refetch_original", async () => {
    const fetched: string[] = [];
    const { dialog } = await openPhoto(
      await png(4000, 3000, "#36c"),
      [4000, 3000],
      fetched,
    );
    await userEvent.click(screen.getByRole("button", { name: "Info" }));
    const detailsReads = () =>
      fetched.filter((path) => path === `/api/photos/v1/assets/${assetId(1)}`);
    await waitFor(() => {
      expect(detailsReads()).toHaveLength(1);
    });
    let loads = 0;
    dialog.addEventListener(
      "load",
      (event) => {
        if (
          event.target instanceof Element &&
          event.target.matches("img.original")
        )
          loads += 1;
      },
      true,
    );
    await userEvent.click(screen.getByRole("button", { name: "Zoom" }));
    const shown = await waitFor(() => {
      const image = present(
        dialog.querySelector<HTMLImageElement>("img.original"),
      );
      expect(image.hidden).toBe(false);
      return image;
    });
    const buckets = () =>
      fetched.filter((path) => path === "/api/photos/v1/timeline/buckets")
        .length;
    const before = { buckets: buckets(), details: detailsReads().length };

    window.dispatchEvent(new Event("focus"));
    window.dispatchEvent(new Event("focus"));
    await waitFor(() => {
      expect(buckets()).toBeGreaterThan(before.buckets);
      expect(detailsReads().length).toBeGreaterThan(before.details);
    });
    await new Promise((resolve) => setTimeout(resolve, 200));

    expect(loads).toBe(1);
    expect(dialog.querySelectorAll("img.original")).toHaveLength(1);
    expect(dialog.querySelector("img.original")).toBe(shown);
    expect(shown.hidden).toBe(false);
    expect(dialog.querySelector("img.preview")).toBeNull();
  });

  it("repeated_plus_keeps_original_and_panning", async () => {
    const { dialog, region } = await openZoomed();
    const shown = present(
      region.querySelector<HTMLImageElement>("img.original"),
    );

    await userEvent.keyboard("+=");
    await new Promise((resolve) => setTimeout(resolve, 100));

    expect(dialog.querySelector("img.original")).toBe(shown);
    expect(shown.hidden).toBe(false);
    expect(shown.naturalWidth).toBe(4000);
    expect(dialog.querySelector(".canvas.actual")).toBe(region);
    await tabTo(region);
    await userEvent.keyboard("{ArrowRight}{ArrowDown}");
    await waitFor(() => {
      expect(region.scrollLeft).toBeGreaterThan(0);
      expect(region.scrollTop).toBeGreaterThan(0);
    });
    expect(dialog.textContent).toContain("1 of 2 loaded");
  });
});

function present<T>(value: T | null | undefined): T {
  if (value === null || value === undefined)
    throw new Error("expected the element to exist");
  return value;
}
