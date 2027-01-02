import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const id = (n: number) =>
  `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag: '"x"' },
  });

let picture = "";
beforeAll(() => {
  const canvas = document.createElement("canvas");
  canvas.width = 120;
  canvas.height = 80;
  canvas.getContext("2d")?.fillRect(0, 0, 120, 80);
  picture = canvas.toDataURL();
});

const mounted: (() => void)[] = [];
afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  document.documentElement.style.fontSize = "";
  await page.viewport(414, 896);
});

const dialog = () => {
  const found = document.querySelector<HTMLElement>("dialog.fullscreen[open]");
  if (!found) throw new Error("no viewer");
  return found;
};
const button = (name: string) => {
  const found = [
    ...dialog().querySelectorAll<HTMLElement>("button[aria-label]"),
  ].find((one) => one.getAttribute("aria-label") === name);
  if (!found) throw new Error(`no ${name}`);
  return found;
};
const box = (selector: string) => {
  const found = dialog().querySelector(selector);
  if (!found) throw new Error(`no ${selector}`);
  return found.getBoundingClientRect();
};

/** The timeline over three photos, the viewer open on the one in the middle. */
async function openViewer(width: number, height = 800): Promise<void> {
  await page.viewport(width, height);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.api.mediaUrl = (path) =>
    path.includes("/thumbnail/") ? picture : `/__missing__${path}`;
  const items = [1, 2, 3].map((n) => ({
    id: id(n),
    taken_local: `2026-09-24T10:00:0${String(n)}`,
    w: 1200,
    h: 800,
    kind: "photo",
    duration_ms: null,
    has_motion: false,
    favourite: false,
    archived: false,
    thumbhash: null,
    thumb_v: "v1",
  }));
  ctx.api.fetch = (path) => {
    const { pathname } = new URL(path, location.origin);
    if (pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(
        json({ buckets: [{ key: "2026-09", count: 3, etag: '"b"' }] }),
      );
    if (pathname === "/api/photos/v1/timeline/buckets/2026-09")
      return Promise.resolve(json({ items }));
    if (/\/assets\/[^/]+$/.test(pathname))
      return Promise.resolve(
        json({
          id: id(2),
          kind: "photo",
          file_name: "IMG_2.jpg",
          taken_local: "2026-09-24 10:00:02.0",
          tz_offset_min: 120,
          sources: { taken: "exif" },
          camera: { exposure_s: null },
          description: null,
          width: 1200,
          height: 800,
          duration_ms: null,
        }),
      );
    return Promise.resolve(json({ items: [], next_cursor: null }));
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  await waitFor(() => {
    expect(document.querySelectorAll('[role="option"]')).toHaveLength(3);
  });
  document.querySelector<HTMLElement>('[role="listbox"]')?.focus();
  await userEvent.keyboard("{ArrowRight}{ArrowRight}{Enter}");
  await waitFor(() => {
    expect(button("Info").getBoundingClientRect().height).toBeGreaterThan(0);
  });
}

describe("The viewer's tools on a wide window", () => {
  it.each([800, 1280])(
    "stand_on_the_title_s_line_above_the_picture_at_%i",
    async (width) => {
      await openViewer(width);
      const title = box("h2");
      const close = button("Close").getBoundingClientRect();
      for (const name of ["Info", "Favourite"]) {
        const at = button(name).getBoundingClientRect();
        expect(at.top, name).toBeLessThan(title.bottom);
        expect(at.left, name).toBeGreaterThanOrEqual(title.right);
        expect(at.right, name).toBeLessThanOrEqual(close.left);
        expect(at.bottom, name).toBeLessThanOrEqual(box(".stage").top);
      }
      expect(dialog().querySelector(".actions")).toBeNull();
      expect(box(".stage").bottom).toBeGreaterThan(window.innerHeight - 48);
    },
  );

  it("are_reached_by_tab_from_the_top_to_the_picture_and_info_has_the_focus_first", async () => {
    await openViewer(1280);
    expect(document.activeElement).toBe(button("Info"));
    const seen: (string | null)[] = [];
    for (let n = 0; n < 7; n++) {
      await userEvent.tab();
      seen.push(document.activeElement?.getAttribute("aria-label") ?? null);
    }
    expect(seen).toEqual([
      "Zoom",
      "Favourite",
      "Archive",
      "Add to album",
      "Download original",
      "Close",
      "Previous photo",
    ]);
  });

  it("go_back_under_the_picture_when_the_window_gets_narrow_and_keep_the_focus_in_the_viewer", async () => {
    await openViewer(1280);
    button("Favourite").focus();
    await page.viewport(390, 800);
    await waitFor(() => {
      expect(
        button("Favourite").getBoundingClientRect().top,
      ).toBeGreaterThanOrEqual(box(".stage").bottom);
    });
    await waitFor(() => {
      expect(dialog().contains(document.activeElement)).toBe(true);
    });
  });
});

describe("The steps to the photos beside", () => {
  it.each([
    [320, 640],
    [390, 800],
    [800, 800],
    [1280, 800],
    [844, 390],
  ])("are_round_and_at_the_sides_at_%i_by_%i", async (width, height) => {
    await openViewer(width, height);
    const stage = box(".stage");
    const back = button("Previous photo");
    const on = button("Next photo");
    for (const step of [back, on]) {
      const at = step.getBoundingClientRect();
      expect(at.width).toBeCloseTo(at.height, 0);
      expect(at.width).toBeGreaterThanOrEqual(36);
      expect(
        Math.abs(at.top + at.height / 2 - stage.top - stage.height / 2),
      ).toBeLessThan(2);
      const round = parseFloat(getComputedStyle(step).borderTopLeftRadius);
      expect(round).toBeGreaterThanOrEqual(at.width / 2);
    }
    const middle = stage.left + stage.width / 2;
    expect(back.getBoundingClientRect().right).toBeLessThan(middle - 60);
    expect(on.getBoundingClientRect().left).toBeGreaterThan(middle + 60);
    expect(dialog().scrollWidth).toBeLessThanOrEqual(dialog().clientWidth);
    expect(dialog().scrollHeight).toBeLessThanOrEqual(
      dialog().clientHeight + 1,
    );
    await userEvent.click(on);
    await waitFor(() => {
      expect(dialog().textContent).toContain("3 of 3 loaded");
    });
    expect(on.getAttribute("aria-disabled")).toBe("true");
  });

  it("do_not_have_the_focus_when_a_phone_opens_the_viewer", async () => {
    await openViewer(390);
    expect(
      document.activeElement?.getAttribute("aria-label") ?? "",
    ).not.toContain("photo");
    await userEvent.keyboard("{Enter}");
    expect(dialog().textContent).toContain("2 of 3 loaded");
  });
});

describe("The panel with the details", () => {
  it.each([390, 1280])(
    "has_a_heading_and_closes_with_its_own_button_at_%i",
    async (width) => {
      await openViewer(width);
      await userEvent.click(button("Info"));
      const heading = dialog().querySelector(".info h3");
      expect(heading?.textContent).toBe("Details");
      const close = button("Close details");
      const at = close.getBoundingClientRect();
      expect(at.top).toBeLessThan(box(".info h3").bottom);
      expect(at.right).toBeLessThanOrEqual(box(".info").right);

      await userEvent.click(close);

      expect(dialog().querySelector(".info")?.checkVisibility()).toBe(false);
      expect(button("Info").getAttribute("aria-expanded")).toBe("false");
      expect(document.activeElement).toBe(button("Info"));
      expect(dialog().hasAttribute("open")).toBe(true);
    },
  );
});
