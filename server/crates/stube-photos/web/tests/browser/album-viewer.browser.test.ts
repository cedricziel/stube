import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const gid = (n: number) =>
  `stube:photos:album:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const photo = (n: number) => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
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

/** What a read of the album's photos answers: the `read`th read (from 1) of the page after `cursor`. */
type Pages = (
  cursor: string | null,
  read: number,
) => { items: unknown[]; next_cursor: string | null };

async function openAlbum(
  width: number,
  pages: Pages,
  route = `/albums/${encodeURIComponent(gid(1))}`,
) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route,
  });
  let reads = 0;
  ctx.api.fetch = (target, init) => {
    const url = new URL(target, location.origin);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(json({ buckets: [] }));
    if (url.pathname === "/api/photos/v1/albums")
      return Promise.resolve(json({ items: [], next_cursor: null }));
    if (url.pathname.endsWith("/assets")) {
      reads += 1;
      return Promise.resolve(
        json(pages(url.searchParams.get("cursor"), reads)),
      );
    }
    if (
      url.pathname === "/api/photos/v1/assets/state" &&
      init?.method === "POST"
    )
      return Promise.resolve(
        json({ results: [{ id: "x", status: "updated" }] }),
      );
    if (/\/albums\/[^/]+$/.test(url.pathname))
      return Promise.resolve(
        json({
          id: gid(1),
          title: "Summer",
          description: "",
          cover: null,
          sort: "taken_desc",
          revision: 1,
          role: "owner",
          updated_at: "2026-07-12T10:00:00Z",
        }),
      );
    return Promise.resolve(json({}));
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  return ctx;
}

const list = () => document.querySelector<HTMLElement>('[role="listbox"]');
const tiles = () => [
  ...document.querySelectorAll<HTMLElement>('[role="listbox"] [role="option"]'),
];
const viewer = () => document.querySelector<HTMLDialogElement>("dialog[open]");
const title = () => document.querySelector<HTMLElement>("h1");
const press = (label: string) => {
  const found = [
    ...(viewer()?.querySelectorAll<HTMLButtonElement>("button") ?? []),
  ].find((b) => b.getAttribute("aria-label") === label);
  if (!found) throw new Error(`no ${label} button`);
  return userEvent.click(found);
};
const tileAt = (index: number): HTMLElement => {
  const found = tiles()[index];
  if (!found) throw new Error(`no tile ${String(index)}`);
  return found;
};

const all =
  (...ns: number[]): Pages =>
  () => ({ items: ns.map(photo), next_cursor: null });

describe.each([
  ["desktop", 1280],
  ["phone", 414],
])("The viewer from an album at %s width", (_, width) => {
  it("click_then_close_viewer_focus_and_active_descendant_agree", async () => {
    await openAlbum(width, all(1, 2, 3, 4));
    await waitFor(() => {
      expect(tiles()).toHaveLength(4);
    });

    await userEvent.click(tileAt(2));
    await waitFor(() => {
      expect(viewer()).not.toBeNull();
    });
    await userEvent.keyboard("{Escape}");

    await waitFor(() => {
      expect(viewer()).toBeNull();
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(list());
    });
    expect(list()?.getAttribute("aria-activedescendant")).toBe(tileAt(2).id);
  });

  it("viewer_close_returns_to_page_two_tile", async () => {
    const pages: Pages = (cursor) =>
      cursor === "c1"
        ? { items: [5, 6, 7].map(photo), next_cursor: null }
        : { items: [1, 2, 3, 4].map(photo), next_cursor: "c1" };
    await openAlbum(width, pages);
    await waitFor(() => {
      expect(tiles()).toHaveLength(7);
    });

    await userEvent.click(tileAt(5));
    await waitFor(() => {
      expect(viewer()).not.toBeNull();
    });
    await press("Next photo");
    await userEvent.keyboard("{Escape}");

    await waitFor(() => {
      expect(viewer()).toBeNull();
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(list());
    });
    expect(list()?.getAttribute("aria-activedescendant")).toBe(tileAt(6).id);
  });

  it("viewer_close_when_tile_gone_focuses_title", async () => {
    // The album's second read, after the write, no longer holds photo 1.
    const pages: Pages = (_, read) => ({
      items: (read === 1 ? [1, 2] : [2]).map(photo),
      next_cursor: null,
    });
    await openAlbum(width, pages);
    await waitFor(() => {
      expect(tiles()).toHaveLength(2);
    });
    await userEvent.click(tileAt(0));
    await waitFor(() => {
      expect(viewer()).not.toBeNull();
    });

    await press("Favourite");

    await waitFor(() => {
      expect(viewer()).toBeNull();
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(title());
    });
    expect(tiles()).toHaveLength(1);
  });

  it("leaving_the_album_closes_the_viewer_and_leaves_the_page_usable", async () => {
    const ctx = await openAlbum(width, all(1, 2));
    await waitFor(() => {
      expect(tiles()).toHaveLength(2);
    });
    await userEvent.click(tileAt(0));
    await waitFor(() => {
      expect(viewer()).not.toBeNull();
    });

    ctx.navigate("/albums");

    await waitFor(() => {
      expect(
        document.querySelector('section[aria-label="Albums"]'),
      ).not.toBeNull();
    });
    expect(viewer()).toBeNull();
    expect(
      document
        .querySelector('section[aria-label="Albums"]')
        ?.closest("[inert]"),
    ).toBeNull();
    const nav = document.querySelector<HTMLElement>(
      'nav[aria-label="Photos sections"] [data-section="albums"]',
    );
    if (!nav) throw new Error("no nav");
    await userEvent.click(nav);
    expect(document.activeElement).toBe(nav);
  });
});
