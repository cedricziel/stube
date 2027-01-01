import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { viewerStatusText } from "../status.ts";

const id = "00000000-0000-7000-8000-000000000001";
const tile = {
  id: `stube:photos:asset:${id}`,
  taken_local: "2026-07-12T10:00:01",
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  thumbhash: null,
  thumb_v: "v1",
};
const details = {
  id: tile.id,
  kind: "photo",
  file_name: "IMG_1.jpg",
  taken_local: "2026-07-12 10:00:01.0",
  tz_offset_min: 120,
  sources: { taken: "exif" },
  camera: {
    make: "Pixel",
    model: "8",
    lens: null,
    f_number: 1.8,
    exposure_s: 0.005,
    iso: 100,
    focal_mm: 6.9,
  },
  description:
    "A long description that wraps over several lines in a narrow panel",
  width: 4000,
  height: 3000,
  duration_ms: null,
  place: { city: "Munich", region: "Bavaria", country: "Germany" },
  location: { latitude: 48.1, longitude: 11.5, altitude: null },
  file_path: "Photos/Holidays/2026/A very long folder name/IMG_1.jpg",
  source: { file: "stube:files:file:00000000-0000-7000-8000-000000000101" },
};

const mounted: (() => void)[] = [];

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json" },
  });

async function openInfo(count = 1) {
  const opened: unknown[][] = [];
  const reads = { source: true };
  const tiles = Array.from({ length: count }, (_, index) => ({
    ...tile,
    id: `stube:photos:asset:00000000-0000-7000-8000-${String(index + 1).padStart(12, "0")}`,
    taken_local: `2026-07-12T10:00:0${String(index + 1)}`,
  }));
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.api.mediaUrl = (path) => `/__missing__${path}`;
  ctx.objects.open = (...args) => {
    opened.push(args);
    return Promise.resolve();
  };
  ctx.api.fetch = (path) => {
    const { pathname } = new URL(path, location.origin);
    if (pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(
        json({
          buckets: [{ key: "2026-07", count: tiles.length, etag: '"b"' }],
        }),
      );
    const read = /\/assets\/([^/]+)$/.exec(pathname);
    if (read) {
      const { source, ...rest } = details;
      return Promise.resolve(
        json({
          ...(reads.source ? details : rest),
          id: `stube:photos:asset:${read[1] ?? ""}`,
        }),
      );
    }
    return Promise.resolve(json({ items: tiles }));
  };
  const handle = mount(element, ctx);
  mounted.push(() => {
    void handle.unmount();
  });
  const listbox = await screen.findByRole("listbox", {
    name: "Photo timeline",
  });
  await waitFor(() => {
    expect(listbox.querySelectorAll('[role="option"]')).toHaveLength(count);
  });
  listbox.focus();
  await userEvent.keyboard("{ArrowRight}{Enter}");
  const dialog = await screen.findByRole("dialog");
  const toggle = screen.getByRole("button", { name: "Info" });
  return {
    listbox,
    dialog,
    toggle,
    opened,
    reads,
    stage: present(dialog.querySelector(".stage")),
  };
}

describe("Photos viewer info panel browser behavior", () => {
  it("breaks_the_words_of_the_date_with_a_hyphen_and_no_name_of_a_file", async () => {
    const { toggle } = await openInfo();
    await userEvent.click(toggle);
    const panel = await screen.findByRole("complementary", { name: "Details" });
    const broken = await waitFor(() => {
      const rows = [...panel.querySelectorAll("dd")].map(
        (dd) => [dd.textContent, getComputedStyle(dd).hyphens] as const,
      );
      expect(rows.length).toBeGreaterThan(3);
      return rows.filter(([, hyphens]) => hyphens === "auto");
    });
    expect(broken).toHaveLength(1);
    expect(broken[0]?.[0]).toContain("2026");
  });

  it("info_panel_stacks_below_preview_on_compact_width", async () => {
    for (const [width, stacked] of [
      [390, true],
      [1280, false],
    ] as const) {
      await page.viewport(width, 800);
      const { dialog, toggle, stage } = await openInfo();
      await userEvent.click(toggle);
      const panel = await screen.findByRole("complementary", {
        name: "Details",
      });
      await waitFor(() => {
        expect(panel.textContent).toContain("Photos/Holidays");
      });

      const [preview, details] = [stage, panel].map((element) =>
        element.getBoundingClientRect(),
      );
      if (stacked)
        expect(details?.top).toBeGreaterThanOrEqual(preview?.bottom ?? 0);
      else {
        expect(details?.left).toBeGreaterThanOrEqual(preview?.right ?? 0);
        expect(details?.top).toBeLessThan(preview?.bottom ?? 0);
      }
      expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(
        innerWidth,
      );
      expect(panel.scrollWidth).toBeLessThanOrEqual(panel.clientWidth);
      expect(
        screen.getByRole("button", { name: "Close" }).getBoundingClientRect()
          .bottom,
      ).toBeLessThanOrEqual(innerHeight);
      await userEvent.keyboard("{Escape}");
      await waitFor(() => {
        expect(dialog.hasAttribute("open")).toBe(false);
      });
      mounted.pop()?.();
      document.body.replaceChildren();
    }
  });

  it("info_toggle_works_with_enter_and_space", async () => {
    await page.viewport(1280, 800);
    const { toggle } = await openInfo();
    toggle.focus();

    await userEvent.keyboard("{Enter}");
    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    await userEvent.keyboard(" ");
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    await userEvent.keyboard("{Tab}");
    expect(
      present(toggle.closest("dialog")).contains(document.activeElement),
    ).toBe(true);
  });

  it("show_in_files_vanishing_keeps_keyboard_navigation", async () => {
    await page.viewport(1280, 800);
    const { listbox, dialog, toggle, reads } = await openInfo(2);
    const reach = async (control: HTMLElement) => {
      let tabs = 0;
      while (document.activeElement !== control && tabs < 10) {
        await userEvent.tab();
        tabs++;
      }
      expect(document.activeElement).toBe(control);
    };
    await reach(toggle);
    await userEvent.keyboard("{Enter}");
    const files = await screen.findByRole("button", { name: "Show in Files" });
    await reach(files);

    // The next read of the same asset no longer carries `source`.
    reads.source = false;
    window.dispatchEvent(new Event("focus"));

    await waitFor(() => {
      expect(
        screen.queryByRole("button", { name: "Show in Files" }),
      ).toBeNull();
    });
    await waitFor(() => {
      expect(dialog.contains(document.activeElement)).toBe(true);
    });
    expect(document.activeElement).not.toBe(document.body);
    await userEvent.keyboard("{ArrowRight}");
    expect(dialog.textContent).toContain("2 of 2 loaded");

    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(document.activeElement).toBe(listbox);
  });

  it("show_in_files_stands_apart_from_the_facts", async () => {
    await page.viewport(1280, 800);
    const { toggle } = await openInfo();
    await userEvent.click(toggle);
    const files = await screen.findByRole("button", { name: "Show in Files" });
    const facts = present(files.closest("aside")?.querySelector("dl"));
    expect(
      files.getBoundingClientRect().top - facts.getBoundingClientRect().bottom,
    ).toBeGreaterThanOrEqual(12);
  });

  it("show_in_files_from_info_panel", async () => {
    await page.viewport(1280, 800);
    const before = location.href;
    const { dialog, toggle, opened } = await openInfo();
    const reach = async (control: HTMLElement) => {
      let tabs = 0;
      while (document.activeElement !== control && tabs < 10) {
        await userEvent.tab();
        tabs++;
      }
      expect(document.activeElement).toBe(control);
      return tabs;
    };

    toggle.blur();
    document.body.focus();
    expect(await reach(toggle)).toBeGreaterThanOrEqual(1);
    await userEvent.keyboard("{Enter}");
    const files = await screen.findByRole("button", { name: "Show in Files" });
    expect(await reach(files)).toBeGreaterThanOrEqual(1);

    await userEvent.keyboard("{Enter}");
    await userEvent.keyboard(" ");

    const file = "stube:files:file:00000000-0000-7000-8000-000000000101";
    expect(opened).toEqual([[file], [file]]);
    expect(dialog.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).toBe(files);
    expect(viewerStatusText()).toBe("");
    expect(location.href).toBe(before);
  });
});

function present<T>(value: T | null | undefined): T {
  if (value === null || value === undefined)
    throw new Error("expected the element to exist");
  return value;
}
