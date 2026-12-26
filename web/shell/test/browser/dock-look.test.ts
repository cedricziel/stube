import "@stube/tokens/tokens.css";
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import Dock from "../../src/dock/Dock.svelte";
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
    `nav button[title="${name}"] [data-app-tile]`,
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
});
