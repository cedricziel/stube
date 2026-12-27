import { afterEach, describe, expect, it } from "vitest";
import { fireEvent, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const mounted: (() => void)[] = [];
afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

const ALBUM = "stube:photos:album:00000000-0000-7000-8000-000000000001";
const photo = (n: number) => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  // Its own minute: a tile's label must stay unique, or a click on it can match the others.
  taken_local: `2026-07-12 10:${String(n % 60).padStart(2, "0")}:00.0`,
  w: 320,
  h: 240,
  kind: "photo",
  favourite: false,
  archived: false,
  has_motion: false,
  thumbhash: null,
  thumb_v: "1",
});
const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag: '"x"' },
  });

async function open(route: string, role = "owner") {
  await page.viewport(1280, 800);
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" }, route });
  const writes: { path: string; body: unknown }[] = [];
  ctx.api.fetch = (target, init) => {
    const url = new URL(target, location.origin);
    if (init?.method && init.method !== "GET") {
      const body = JSON.parse(typeof init.body === "string" ? init.body : "null") as unknown;
      writes.push({ path: url.pathname, body });
      return Promise.resolve(json({ results: [{ status: "updated" }], removed: [], skipped: [] }));
    }
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(json({ buckets: [{ key: "2026-07", count: 2, etag: '"a"' }] }));
    if (url.pathname.includes("/timeline/buckets/"))
      return Promise.resolve(json({ items: [photo(1), photo(2)] }));
    if (url.pathname.endsWith("/assets"))
      return Promise.resolve(json({ items: [photo(1), photo(2)], next_cursor: null }));
    if (/\/albums\/[^/]+$/.test(url.pathname))
      return Promise.resolve(
        json({
          id: ALBUM,
          title: "Summer",
          description: "",
          cover: null,
          sort: "taken_desc",
          revision: 1,
          role,
          updated_at: "2026-07-12T10:00:00Z",
        }),
      );
    return Promise.resolve(json({ items: [], albums: [] }));
  };
  const handle = mount(element, ctx);
  element.style.height = "100vh";
  mounted.push(() => void handle.unmount());
  await waitFor(() => {
    expect(tiles()).toHaveLength(2);
  });
  return { writes };
}

const tiles = () => [...document.querySelectorAll<HTMLElement>('[role="listbox"] [role="option"]')];
const tile = (n: number) => {
  const found = tiles()[n];
  if (!found) throw new Error("no tile");
  return found;
};
const listbox = () => tile(0).closest<HTMLElement>('[role="listbox"]');
const menu = () => document.querySelector<HTMLElement>('[role="menu"]:popover-open');
const offered = () =>
  [...(menu()?.querySelectorAll('[role="menuitem"]') ?? [])].map((each) =>
    each.textContent.replace(/\s+/g, " ").trim(),
  );
const rightClick = (n: number) => userEvent.click(tile(n), { button: "right" });
const choose = async (name: RegExp) => {
  const found = [...(menu()?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])].find(
    (each) => name.test(each.textContent),
  );
  if (!found) throw new Error("not offered");
  await userEvent.click(found);
};

describe("The menu of an item", () => {
  it("offers_the_timeline_actions_and_favourites_that_item_alone", async () => {
    const { writes } = await open("/");

    await rightClick(1);

    expect(offered()).toEqual(["Open Enter", "Add to album…", "Favourite F"]);
    await choose(/^\s*Favourite/);
    await waitFor(() => {
      expect(writes).toEqual([
        { path: "/api/photos/v1/assets/state", body: { assets: [photo(2).id], favourite: true } },
      ]);
    });
    expect(menu()).toBeNull();
    expect(document.activeElement).toBe(listbox());
  });

  it("opens_by_the_menu_key_on_the_active_item_and_closes_with_escape", async () => {
    await open("/");
    listbox()?.focus();
    await userEvent.keyboard("{ArrowRight}");

    await userEvent.keyboard("{Shift>}{F10}{/Shift}");

    await waitFor(() => {
      expect(menu()).not.toBeNull();
    });
    await userEvent.keyboard("{Escape}");
    expect(menu()).toBeNull();
    expect(document.activeElement).toBe(listbox());
  });

  it("favourites_the_active_item_with_f", async () => {
    const { writes } = await open("/");
    listbox()?.focus();
    await userEvent.keyboard("{ArrowRight}");

    await userEvent.keyboard("f");

    await waitFor(() => {
      expect(writes).toHaveLength(1);
    });
  });

  it("opens_by_a_long_press_and_the_release_opens_nothing", async () => {
    await open("/");
    const at = tile(0).getBoundingClientRect();
    const touch = { pointerType: "touch", clientX: at.x + 10, clientY: at.y + 10, bubbles: true };

    await fireEvent.pointerDown(tile(0), touch);
    await waitFor(
      () => {
        expect(menu()).not.toBeNull();
      },
      { timeout: 2000 },
    );
    await fireEvent.pointerUp(tile(0), touch);
    await fireEvent.click(tile(0));

    expect(document.querySelector("dialog[open]")).toBeNull();
    expect(menu()).not.toBeNull();
  });

  it("leaves_a_selection_to_its_bar", async () => {
    await open("/");
    const select = [...document.querySelectorAll("button")].find(
      (each) => each.textContent.trim() === "Select",
    );
    if (select) await userEvent.click(select);

    await rightClick(0);

    expect(menu()).toBeNull();
  });

  it("offers_cover_and_removal_in_an_album_of_ones_own", async () => {
    const { writes } = await open(`/albums/${encodeURIComponent(ALBUM)}`);

    await rightClick(0);

    expect(offered()).toEqual([
      "Open Enter",
      "Set as album cover",
      "Favourite F",
      "Remove from album",
    ]);
    expect(menu()?.querySelector('[role="separator"]')).not.toBeNull();
    await choose(/Remove from album/);
    await waitFor(() => {
      expect(writes.map((each) => each.path)).toEqual([
        "/api/photos/v1/albums/00000000-0000-7000-8000-000000000001/assets/remove",
      ]);
    });
  });

  it("offers_only_what_a_person_the_album_is_shared_with_may_do", async () => {
    await open(`/albums/${encodeURIComponent(ALBUM)}`, "viewer");

    await rightClick(0);

    expect(offered()).not.toContain("Set as album cover");
    expect(offered()).not.toContain("Remove from album");
  });
});
