import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor, within } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const root = document.documentElement;
const mounted: (() => void)[] = [];
const urls: string[] = [];

afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  for (const url of urls.splice(0)) URL.revokeObjectURL(url);
  document.body.replaceChildren();
  delete root.dataset["theme"];
  delete root.dataset["contrast"];
  await page.viewport(414, 896);
});

const id = "00000000-0000-7000-8000-000000000001";
const item = {
  id: `stube:photos:asset:${id}`,
  taken_local: "2026-07-12T10:00:01",
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  archived: false,
  thumbhash: "3OcRJYB4d3h/iIeHeEh3eIhw+j2w",
  thumb_v: "v1",
};

async function png(): Promise<string> {
  const canvas = new OffscreenCanvas(60, 40);
  canvas.getContext("2d")?.fillRect(0, 0, 60, 40);
  const url = URL.createObjectURL(await canvas.convertToBlob());
  urls.push(url);
  return url;
}

/** The viewer over one photo, whose preview the server has or has not. */
async function openViewer(preview?: string): Promise<HTMLElement> {
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.api.mediaUrl = (path) => preview ?? `/__missing__${path}`;
  ctx.api.fetch = (path) => {
    const { pathname } = new URL(path, location.origin);
    const body = pathname.endsWith("/timeline/buckets")
      ? { buckets: [{ key: "2026-07", count: 1, etag: '"b"' }] }
      : pathname.endsWith(id)
        ? {
            ...item,
            file_name: "IMG_1.jpg",
            camera: { exposure_s: null },
            sources: { taken: "exif" },
          }
        : { items: [item] };
    return Promise.resolve(
      new Response(JSON.stringify(body), {
        headers: { "content-type": "application/json", etag: '"x"' },
      }),
    );
  };
  const handle = mount(element, ctx);
  mounted.push(() => {
    void handle.unmount();
  });
  const list = await screen.findByRole("listbox", { name: "Photo timeline" });
  await waitFor(() => {
    expect(list.querySelectorAll('[role="option"]')).toHaveLength(1);
  });
  list.focus();
  await userEvent.keyboard("{ArrowRight}{Enter}");
  return screen.findByRole("dialog");
}

function channels(colour: string): number[] {
  return (colour.match(/[\d.]+/g) ?? []).map(Number);
}

/** How light a colour is, as WCAG measures contrast. */
function light(colour: string): number {
  const [r = 0, g = 0, b = 0] = channels(colour).map((part) => {
    const share = part / 255;
    return share <= 0.04045 ? share / 12.92 : ((share + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** The colour behind an element: its own, or that of the next one around it which has any. */
function ground(element: Element): string {
  for (let at: Element | null = element; at; at = at.parentElement) {
    const colour = getComputedStyle(at).backgroundColor;
    if (channels(colour)[3] !== 0) return colour;
  }
  throw new Error("nothing behind it");
}

function contrast(element: Element): number {
  const [low = 0, high = 0] = [
    light(getComputedStyle(element).color),
    light(ground(element)),
  ].sort((a, b) => a - b);
  return (high + 0.05) / (low + 0.05);
}

const find = (inside: HTMLElement, selector: string): Element => {
  const found = inside.querySelector(selector);
  if (!found) throw new Error(`no ${selector}`);
  return found;
};

describe.each(["light", "dark"])("The viewer in the %s theme", (theme) => {
  it("shows_a_photo_on_the_dark_ground_with_readable_words_and_buttons", async () => {
    root.dataset["theme"] = theme;
    await page.viewport(1280, 800);
    const dialog = await openViewer();

    await within(dialog).findByText("Preview unavailable");
    expect(light(ground(dialog))).toBeLessThan(0.01);
    expect(ground(find(dialog, ".stage"))).toBe(ground(dialog));
    const shown = [
      find(dialog, "h2"),
      find(dialog, ".description"),
      find(dialog, ".unavailable span"),
      ...dialog.querySelectorAll("button"),
    ];
    expect(shown.length).toBeGreaterThan(8);
    for (const element of shown)
      expect(
        contrast(element),
        element.getAttribute("aria-label") ?? element.textContent,
      ).toBeGreaterThanOrEqual(4.5);
  });

  it("keeps_info_in_the_theme_of_the_app", async () => {
    root.dataset["theme"] = theme;
    await page.viewport(1280, 800);
    const dialog = await openViewer();
    await userEvent.click(screen.getByRole("button", { name: "Info" }));

    const panel = await screen.findByRole("complementary", { name: "Details" });
    const behind = light(getComputedStyle(panel).backgroundColor);
    if (theme === "light") expect(behind).toBeGreaterThan(0.8);
    else expect(behind).toBeLessThan(0.05);
    expect(contrast(panel)).toBeGreaterThanOrEqual(4.5);
    expect(dialog.contains(panel)).toBe(true);
  });
});

it("no_blurred_edge_is_left_around_a_photo_that_has_arrived", async () => {
  await page.viewport(1280, 800);
  const dialog = await openViewer(await png());

  await waitFor(() => {
    expect(
      dialog.querySelector<HTMLImageElement>(".preview")?.naturalWidth,
    ).toBe(60);
    expect(dialog.querySelector(".placeholder")).toBeNull();
  });
});
