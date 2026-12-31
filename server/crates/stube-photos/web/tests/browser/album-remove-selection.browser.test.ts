import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const ALBUM = "stube:photos:album:00000000-0000-7000-8000-000000000001";
const UUID = "00000000-0000-7000-8000-000000000001";
const id = (n: number) =>
  `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const photo = (n: number) => ({
  id: id(n),
  taken_local: `2026-07-${String(10 + n)} 10:00:00.0`,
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

const mounted: (() => void)[] = [];
afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

/** The owner's album of photos 1..`count`; a removal takes what it names out, as the server does. */
async function openAlbum(width: number, count: number) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: `/albums/${encodeURIComponent(ALBUM)}`,
  });
  const present = Array.from({ length: count }, (_, index) => index + 1);
  const posts: string[] = [];
  ctx.api.fetch = (target, init) => {
    const url = new URL(target, location.origin);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(json({ buckets: [] }));
    if (url.pathname === `/api/photos/v1/albums/${UUID}/assets/remove` && init?.method === "POST") {
      const body = typeof init.body === "string" ? init.body : "";
      posts.push(body);
      const wanted = (JSON.parse(body) as { assets: string[] }).assets;
      for (const asset of wanted)
        present.splice(
          present.findIndex((n) => id(n) === asset),
          1,
        );
      return Promise.resolve(json({ removed: wanted, skipped: [] }));
    }
    if (url.pathname.endsWith("/assets"))
      return Promise.resolve(json({ items: present.map(photo), next_cursor: null }));
    if (/\/albums\/[^/]+$/.test(url.pathname))
      return Promise.resolve(
        json({
          id: ALBUM,
          title: "Summer",
          description: "",
          cover: null,
          sort: "taken_desc",
          revision: 1,
          role: "owner",
          updated_at: "2026-07-12T10:00:00Z",
        }),
      );
    return Promise.resolve(json({ items: [], next_cursor: null }));
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  return { posts };
}

const list = () => document.querySelector<HTMLElement>('[role="listbox"]');
const tiles = () => [...document.querySelectorAll<HTMLElement>('[role="listbox"] [role="option"]')];
const picked = () => tiles().filter((tile) => tile.getAttribute("aria-selected") === "true");
const viewer = () => document.querySelector<HTMLDialogElement>("dialog[open]");
const title = () => document.querySelector<HTMLElement>("h1");
const named = (name: string): HTMLButtonElement => {
  const found = [...document.querySelectorAll<HTMLButtonElement>("button")].find(
    (b) => (b.getAttribute("aria-label") ?? b.textContent.trim()) === name,
  );
  if (!found) throw new Error(`no ${name} button`);
  return found;
};
/** "Remove from album" in the viewer; on a phone it is behind "More". */
async function removeInViewer(): Promise<void> {
  const more = () => viewer()?.querySelector<HTMLElement>(".viewer-actions button[aria-label='More']");
  const shown = () =>
    [...(viewer()?.querySelectorAll<HTMLElement>(".viewer-actions button") ?? [])].find(
      (one) => one.textContent.trim() === "Remove from album" && one.checkVisibility(),
    );
  await waitFor(() => {
    expect([more()?.checkVisibility(), shown() !== undefined]).toContain(true);
  });
  const opener = more();
  if (opener?.checkVisibility()) await userEvent.click(opener);
  const action = shown();
  if (!action) throw new Error("no Remove from album in the viewer");
  await userEvent.click(action);
}

/** "Remove from album" in the bar; on a phone it is in "More". */
async function removeAction(): Promise<HTMLElement> {
  const shown = () =>
    [...document.querySelectorAll<HTMLElement>('[role="toolbar"] button, [role="menuitem"]')].find(
      (one) => one.textContent.trim() === "Remove from album" && one.checkVisibility(),
    );
  await waitFor(() => {
    expect(shown() ?? named("More").checkVisibility()).toBeTruthy();
  });
  if (!shown()) await userEvent.click(named("More"));
  const found = shown();
  if (!found) throw new Error("no Remove from album");
  return found;
}
const noSidewaysScroll = () => {
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(window.innerWidth);
};

describe.each([
  ["phone 320", 320],
  ["phone 414", 414],
  ["desktop 1280", 1280],
])("Selecting and removing photos of an album at %s", (_, width) => {
  it("the_keyboard_selects_and_removes_and_focus_stays_on_the_grid_at_the_nearest_photo", async () => {
    const server = await openAlbum(width, 6);
    await waitFor(() => {
      expect(tiles()).toHaveLength(6);
    });
    noSidewaysScroll();
    await userEvent.click(named("Select"));
    list()?.focus();

    await userEvent.keyboard("{ArrowRight}{ArrowRight} ");
    await userEvent.keyboard("{Shift>}{ArrowRight}{/Shift}");
    await waitFor(() => {
      expect(picked()).toHaveLength(2);
    });
    const bar = document.querySelector('[role="toolbar"][aria-label="Selection"]');
    expect(bar?.textContent).toContain("2 selected");
    noSidewaysScroll();
    const remove = await removeAction();
    const box = remove.getBoundingClientRect();
    expect(box.left).toBeGreaterThanOrEqual(0);
    expect(box.right).toBeLessThanOrEqual(window.innerWidth);

    await userEvent.click(remove);

    await waitFor(() => {
      expect(tiles()).toHaveLength(4);
    });
    expect(server.posts).toHaveLength(1);
    expect(JSON.parse(server.posts[0] ?? "{}")).toEqual({ assets: [id(3), id(4)] });
    await waitFor(() => {
      expect(document.activeElement).toBe(list());
    });
    expect(list()?.getAttribute("aria-activedescendant")).toBe(tiles()[2]?.id);
    expect(document.querySelector('[role="toolbar"][aria-label="Selection"]')).toBeNull();
    expect(named("Select").getAttribute("aria-pressed")).toBe("false");
    noSidewaysScroll();
  });

  it("escape_leaves_select_mode_and_enter_still_opens_the_viewer", async () => {
    await openAlbum(width, 3);
    await waitFor(() => {
      expect(tiles()).toHaveLength(3);
    });
    await userEvent.click(named("Select"));
    list()?.focus();
    await userEvent.keyboard(" ");
    await waitFor(() => {
      expect(picked()).toHaveLength(1);
    });
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(viewer()).not.toBeNull();
    });
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(viewer()).toBeNull();
    });
    expect(named("Select").getAttribute("aria-pressed")).toBe("true");

    list()?.focus();
    await userEvent.keyboard("{Escape}");

    await waitFor(() => {
      expect(named("Select").getAttribute("aria-pressed")).toBe("false");
    });
    expect(picked()).toHaveLength(0);
  });

  it("removing_every_photo_shows_the_empty_state_and_the_title_takes_focus", async () => {
    await openAlbum(width, 2);
    await waitFor(() => {
      expect(tiles()).toHaveLength(2);
    });
    await userEvent.click(named("Select"));
    list()?.focus();
    await userEvent.keyboard(" {ArrowRight} ");
    await waitFor(() => {
      expect(picked()).toHaveLength(2);
    });

    await userEvent.click(await removeAction());

    await waitFor(() => {
      expect(tiles()).toHaveLength(0);
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(title());
    });
    expect(document.body.textContent).toContain("No photos in this album yet");
    expect(document.querySelector('[role="toolbar"][aria-label="Selection"]')).toBeNull();
    noSidewaysScroll();
  });

  it("removing_from_the_viewer_still_works_and_takes_the_next_photo", async () => {
    const server = await openAlbum(width, 3);
    await waitFor(() => {
      expect(tiles()).toHaveLength(3);
    });
    const second = tiles()[1];
    if (!second) throw new Error("no second photo");
    await userEvent.click(second);
    await waitFor(() => {
      expect(viewer()).not.toBeNull();
    });

    await removeInViewer();

    await waitFor(() => {
      expect(tiles()).toHaveLength(2);
    });
    await waitFor(() => {
      expect(viewer()?.querySelector('[role="status"]')?.textContent).toBe(
        "Removed from this album. It's still in your library.",
      );
    });
    expect(viewer()?.getAttribute("aria-labelledby")).not.toBeNull();
    expect(server.posts).toHaveLength(1);
    expect(JSON.parse(server.posts[0] ?? "{}")).toEqual({ assets: [id(2)] });
    noSidewaysScroll();
  });
});
