import "@stube/tokens/tokens.css";
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import Dock from "../../src/dock/Dock.svelte";
import BottomBar from "../../src/dock/BottomBar.svelte";
import Clock from "../../src/dock/Clock.svelte";
import type { ManifestModule } from "../../src/boot/types.ts";
import { filesFixture, windowsFixture } from "../fixtures.ts";

const files = filesFixture();
const photos: ManifestModule = {
  ...files,
  id: "photos",
  surface: { ...files.surface, nav: { name: "Photos", icon: "photos" } },
};

const views: ReturnType<typeof mount>[] = [];
afterEach(async () => {
  for (const view of views.splice(0)) await unmount(view);
  document.body.replaceChildren();
});

async function showDock(apple = false) {
  await page.viewport(1280, 800);
  const onsearch = vi.fn();
  views.push(
    mount(Dock, {
      target: document.body,
      props: {
        windows: windowsFixture(),
        modules: [files, photos],
        pinned: ["files", "photos"],
        apple,
        onsearch,
      },
    }),
  );
  flushSync();
  return { onsearch };
}

const tile = (name: string): HTMLElement => {
  const found = document.querySelector<HTMLElement>(
    `nav button[aria-label^="${name}"] [data-app-tile]`,
  );
  if (!found) throw new Error(`no tile for ${name}`);
  return found;
};

describe("dock look", () => {
  it("apps_are_tiles_in_their_own_colour_with_a_white_icon", async () => {
    await showDock();
    const colours = ["Files", "Photos"].map(
      (name) => getComputedStyle(tile(name)).backgroundColor,
    );
    expect(colours).toEqual(["rgb(27, 107, 98)", "rgb(178, 90, 20)"]);
    expect(getComputedStyle(tile("Files")).color).toBe("rgb(242, 236, 228)");
  });

  it("the_search_field_names_the_shortcut_and_opens_search", async () => {
    const { onsearch } = await showDock();
    const search = document.querySelector<HTMLButtonElement>(
      'nav button[aria-label="Search, Ctrl K"]',
    );
    expect(search?.textContent).toContain("Search");
    expect(search?.textContent).toContain("Ctrl K");
    search?.click();
    expect(onsearch).toHaveBeenCalledOnce();
  });

  it("names_the_mac_shortcut_on_a_mac", async () => {
    await showDock(true);
    expect(
      document.querySelector('nav button[aria-label="Search, ⌘K"]'),
    ).not.toBeNull();
  });

  it("is_a_card_clear_of_the_window_edges", async () => {
    await showDock();
    const card = document.querySelector(".dock .card")?.getBoundingClientRect();
    const nav = document.querySelector(".dock")?.getBoundingClientRect();
    if (!card || !nav) throw new Error("no dock");
    expect(card.left - nav.left).toBeGreaterThanOrEqual(8);
    expect(nav.right - card.right).toBeGreaterThanOrEqual(8);
    expect(nav.bottom - card.bottom).toBeGreaterThanOrEqual(8);
    expect(nav.height).toBeLessThanOrEqual(64);
  });

  it("many_apps_never_push_search_out_of_reach", async () => {
    await page.viewport(1024, 700);
    const modules = Array.from({ length: 20 }, (_, n): ManifestModule => ({
      ...files,
      id: `app${String(n)}`,
      surface: {
        ...files.surface,
        nav: { name: `App ${String(n)}`, icon: "folder" },
      },
    }));
    views.push(
      mount(Dock, {
        target: document.body,
        props: {
          windows: windowsFixture(),
          modules,
          pinned: modules.map((m) => m.id),
          apple: false,
          onsearch: vi.fn(),
        },
      }),
    );
    flushSync();
    const card = document.querySelector(".dock .card")?.getBoundingClientRect();
    const search = document
      .querySelector('nav button[aria-label="Search, Ctrl K"]')
      ?.getBoundingClientRect();
    if (!card || !search) throw new Error("no dock");
    expect(search.width).toBeGreaterThanOrEqual(44);
    expect(search.width).toBeLessThan(160);
    expect(search.right).toBeLessThanOrEqual(card.right);
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(1024);
  });
});

describe("bottom bar", () => {
  it("keeps_the_mark_and_search_on_a_phone", async () => {
    await page.viewport(390, 844);
    const onsearch = vi.fn();
    views.push(
      mount(BottomBar, {
        target: document.body,
        props: { windows: windowsFixture(), onhome: vi.fn(), onsearch },
      }),
    );
    flushSync();
    const button = (name: string) =>
      document.querySelector<HTMLButtonElement>(
        `nav button[aria-label="${name}"]`,
      );
    const mark = button("Home")?.querySelector("img");
    const drawn = await (await fetch(mark?.src ?? "")).text();
    expect(drawn, "the house chosen for Stube").toMatch(/id=.roof./);
    button("Search")?.click();
    expect(onsearch).toHaveBeenCalledOnce();
    expect(
      button("Search")?.getBoundingClientRect().width,
    ).toBeGreaterThanOrEqual(44);
  });
});

describe("clock", () => {
  const clockAt = (at: string) => {
    vi.useFakeTimers({ now: new Date(at) });
    const view = mount(Clock, {
      target: document.body,
      props: { locale: "en-GB" },
    });
    flushSync();
    return view;
  };

  it("keeps_one_timer_and_drops_it_when_it_goes_away", async () => {
    const view = clockAt("2026-07-12T10:00:58Z");
    try {
      for (let minute = 0; minute < 5; minute++) {
        vi.advanceTimersByTime(60_000);
        flushSync();
        expect(vi.getTimerCount()).toBe(1);
      }
      await unmount(view);
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it("is_right_at_once_when_a_sleeping_tab_comes_back", () => {
    views.push(clockAt("2026-07-12T10:00:10Z"));
    try {
      const shown = () =>
        document.querySelector("time")?.getAttribute("datetime");
      // Asleep for an hour: the wall clock moved on, the timer did not fire.
      vi.setSystemTime(new Date("2026-07-12T11:00:10Z"));
      document.dispatchEvent(new Event("visibilitychange"));
      flushSync();
      expect(shown()).toBe("2026-07-12T11:00:10.000Z");
      expect(vi.getTimerCount()).toBe(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("moves_on_at_the_next_minute_and_the_ones_after", () => {
    vi.useFakeTimers({ now: new Date("2026-07-12T10:00:58Z") });
    try {
      views.push(
        mount(Clock, { target: document.body, props: { locale: "en-GB" } }),
      );
      flushSync();
      const shown = () =>
        document.querySelector("time .time")?.textContent ?? "";
      const first = shown();
      // Each step lands just past a minute, where a timer of the clock fires.
      for (let minute = 0; minute < 3; minute++) {
        const before = shown();
        vi.advanceTimersByTime(minute === 0 ? 3_000 : 60_000);
        flushSync();
        expect(shown()).not.toBe(before);
      }
      expect(shown()).not.toBe(first);
    } finally {
      vi.useRealTimers();
    }
  });

  it("writes_german_time_with_24_hours", () => {
    vi.useFakeTimers({ now: new Date(2026, 11, 26, 14, 5) });
    views.push(
      mount(Clock, { target: document.body, props: { locale: "de-DE" } }),
    );
    flushSync();
    const text = document.querySelector("time")?.textContent ?? "";
    vi.useRealTimers();
    expect(text).toContain("14:05");
    expect(text).toContain("26. Dez");
    expect(text).not.toMatch(/[AP]M/);
  });

  it("writes_english_time_without_a_leading_zero", () => {
    vi.useFakeTimers({ now: new Date(2026, 11, 26, 14, 5) });
    views.push(
      mount(Clock, { target: document.body, props: { locale: "en-US" } }),
    );
    flushSync();
    const text = document.querySelector(".time")?.textContent ?? "";
    vi.useRealTimers();
    expect(text).toMatch(/^2:05\sPM$/);
  });
});
