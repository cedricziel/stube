import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const assetId = (n: number) => `00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const items = [1, 2].map((n) => ({
  id: `stube:photos:asset:${assetId(n)}`,
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 1600,
  h: 1200,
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
  new Response(JSON.stringify(body), { headers: { "content-type": "application/json", etag } });

/** A solid-colour PNG of the given size, as an object URL. */
async function png(width: number, height: number, colour: string): Promise<string> {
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
async function openPhoto(original: string) {
  const preview = await png(80, 60, "#c33");
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.api.mediaUrl = (path) => (path.endsWith("/original") ? original : preview);
  ctx.api.fetch = (path) => {
    const { pathname } = new URL(path, location.origin);
    return Promise.resolve(
      pathname === "/api/photos/v1/timeline/buckets"
        ? json({ buckets: [{ key: "2026-07", count: items.length, etag: '"b"' }] }, '"list"')
        : json({ items }, '"c"'),
    );
  };
  const handle = mount(element, ctx);
  mounted.push(() => {
    void handle.unmount();
  });
  const listbox = await screen.findByRole("listbox", { name: "Photo timeline" });
  await waitFor(() => {
    expect(listbox.querySelectorAll('[role="option"]')).toHaveLength(2);
  });
  listbox.focus();
  await userEvent.keyboard("{ArrowRight}{Enter}");
  const dialog = await screen.findByRole("dialog");
  expect(dialog.textContent).toContain("1 of 2 loaded");
  return { listbox, dialog, zoom: () => screen.getByRole("button", { name: "Zoom" }) };
}

describe("Photos zoom in a real browser", () => {
  it("zoom_shows_decodable_original_at_actual_size", async () => {
    const { dialog, zoom } = await openPhoto(await png(1600, 1200, "#36c"));
    expect(dialog.querySelector("img.original")).toBeNull();

    await userEvent.click(zoom());

    const original = await waitFor(() => {
      const image = present(dialog.querySelector<HTMLImageElement>("img.original"));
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
      new Blob([new Uint8Array([0, 0, 0, 24, 102, 116, 121, 112, 104, 101, 105, 99])], {
        type: "image/heic",
      }),
    );
    urls.push(heic);
    const page = location.href;
    const { dialog, zoom } = await openPhoto(heic);

    await userEvent.click(zoom());

    await waitFor(() => {
      expect(screen.getByRole("status").textContent).toContain("The original can't be shown here");
    });
    expect(dialog.querySelector("img.original")).toBeNull();
    expect(dialog.querySelector("img.preview")).not.toBeNull();
    expect(location.href).toBe(page);
    expect(document.querySelector("[download]")).toBeNull();
    expect(screen.getByRole("dialog")).toBe(dialog);
  });

  it("arrows_and_escape_still_work_when_zoomed", async () => {
    const { listbox, dialog, zoom } = await openPhoto(await png(1600, 1200, "#36c"));
    await userEvent.click(zoom());
    await waitFor(() => {
      expect(present(dialog.querySelector<HTMLImageElement>("img.original")).hidden).toBe(false);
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

function present<T>(value: T | null | undefined): T {
  if (value === null || value === undefined) throw new Error("expected the element to exist");
  return value;
}
