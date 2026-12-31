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

const gate = () => {
  let open: () => void = () => undefined;
  const promise = new Promise<void>((resolve) => {
    open = resolve;
  });
  return {
    promise,
    open: () => {
      open();
    },
  };
};

/**
 * One album of photos 1..3 whose listed count is 5; a removal takes a photo out and the server's
 * count afterwards is 9 (its own to decide). The answer of the removal and the second read of the
 * list wait for `removal` and `refresh` when they are given.
 */
async function openAlbums(width: number, hold: { removal?: Promise<void>; refresh?: Promise<void> }) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: "/albums",
  });
  const present = [1, 2, 3];
  let count = 5;
  let lists = 0;
  let held = false;
  const posts: string[] = [];
  ctx.api.fetch = async (target, init) => {
    const url = new URL(target, location.origin);
    // The switch's number reads the shared list beside every visit; these tests are about the own one.
    // The sidebar's reads, in the largest pages, are not the ones counted here.
    if (url.searchParams.has("limit")) return Promise.resolve(new Response('{"items":[],"next_cursor":null}'));
    if (url.searchParams.get("filter") === "shared") return Promise.resolve(json({ items: [], next_cursor: null }));
    if (url.pathname === "/api/photos/v1/timeline/buckets") return json({ buckets: [] });
    if (url.pathname === `/api/photos/v1/albums/${UUID}/assets/remove` && init?.method === "POST") {
      posts.push(typeof init.body === "string" ? init.body : "");
      await hold.removal;
      const wanted = (JSON.parse(posts.at(-1) ?? "{}") as { assets: string[] }).assets;
      for (const asset of wanted) present.splice(present.findIndex((n) => id(n) === asset), 1);
      count = 9;
      return json({ removed: wanted, skipped: [] });
    }
    if (url.pathname === `/api/photos/v1/albums/${UUID}/assets`)
      return json({ items: present.map(photo), next_cursor: null });
    if (url.pathname === `/api/photos/v1/albums/${UUID}`)
      return json({
        id: ALBUM,
        title: "Summer",
        description: "",
        cover: id(1),
        sort: "taken_desc",
        revision: count === 9 ? 2 : 1,
        role: "owner",
        updated_at: "2026-07-12T10:00:00Z",
      });
    if (url.pathname === "/api/photos/v1/albums") {
      lists += 1;
      // Coming to the front reads the list too; the read held is the one after the removal.
      if (posts.length > 0 && !held) {
        held = true;
        await hold.refresh;
      }
      return json({
        items: [
          {
            id: ALBUM,
            title: "Summer",
            description: "",
            count,
            cover: id(1),
            role: "owner",
            shared: false,
            updated_at: "2026-07-12T10:00:00Z",
          },
        ],
        next_cursor: null,
      });
    }
    return json({ items: [], next_cursor: null });
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  return { posts, lists: () => lists };
}

const tile = () => document.querySelector<HTMLElement>(`[data-album-id="${ALBUM}"]`);
/** The album's tile, which the test needs on screen. */
const shownTile = (): HTMLElement => {
  const found = tile();
  if (!found) throw new Error("no tile for the album");
  return found;
};
const countText = () =>
  (tile()?.querySelector(".count")?.textContent ?? "").replace(/\s+/g, " ").trim();
const viewer = () => document.querySelector<HTMLDialogElement>("dialog[open]");
const viewerButton = (name: string) => {
  const found = [...(viewer()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find(
    (b) => (b.getAttribute("aria-label") ?? b.textContent.trim()) === name,
  );
  if (!found) throw new Error(`no ${name} button`);
  return found;
};
const options = () =>
  [...document.querySelectorAll<HTMLElement>('[role="listbox"] [role="option"]')];
const statusText = () =>
  [...document.querySelectorAll('[role="status"]')].map((node) => node.textContent.trim()).join("");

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

/** Album, then its second photo in the viewer, and Remove pressed. */
async function removeSecondPhoto(): Promise<void> {
  await waitFor(() => {
    expect(tile()).not.toBeNull();
  });
  await userEvent.click(shownTile());
  await waitFor(() => {
    expect(options()).toHaveLength(3);
  });
  const second = options()[1];
  if (!second) throw new Error("no second photo");
  await userEvent.click(second);
  await waitFor(() => {
    expect(viewer()).not.toBeNull();
  });
  await removeInViewer();
}

async function backToTheList(): Promise<void> {
  await waitFor(() => {
    expect(viewer()).not.toBeNull();
  });
  await userEvent.click(viewerButton("Close"));
  await waitFor(() => {
    expect(viewer()).toBeNull();
  });
  await userEvent.click(page.getByRole("button", { name: "Back to Albums", exact: true }));
  await waitFor(() => {
    expect(tile()).not.toBeNull();
  });
}

function fits(): void {
  const count = shownTile().querySelector(".count");
  if (!count) throw new Error("no count");
  const box = count.getBoundingClientRect();
  expect(box.left).toBeGreaterThanOrEqual(0);
  expect(box.right).toBeLessThanOrEqual(window.innerWidth);
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(window.innerWidth);
  expect(shownTile().scrollWidth).toBeLessThanOrEqual(shownTile().clientWidth);
}

describe.each([
  ["phone 320", 320],
  ["phone 414", 414],
  ["desktop 1280", 1280],
])("An album's count after a removal at %s", (_, width) => {
  it("the_return_to_the_list_says_updating_then_shows_the_servers_count_and_keeps_focus", async () => {
    const refresh = gate();
    const server = await openAlbums(width, { refresh: refresh.promise });
    await removeSecondPhoto();
    await waitFor(() => {
      expect(server.posts).toHaveLength(1);
    });

    await backToTheList();

    // No number while the read that follows the removal is out; the placeholder fits too.
    await waitFor(() => {
      expect(countText()).toBe("Updating count…");
    });
    fits();
    refresh.open();
    await waitFor(() => {
      expect(countText()).toBe("9 items");
    });
    fits();
    expect(document.activeElement).toBe(tile());
    expect(statusText()).toBe("");
  });

  it("a_removal_still_out_on_return_says_updating_and_settles_silently", async () => {
    const removal = gate();
    const server = await openAlbums(width, { removal: removal.promise });
    await removeSecondPhoto();
    await waitFor(() => {
      expect(server.posts).toHaveLength(1);
    });

    await backToTheList();

    expect(countText()).toBe("Updating count…");
    fits();
    const focused = document.activeElement;
    removal.open();
    await waitFor(() => {
      expect(countText()).toBe("9 items");
    });
    fits();
    expect(document.activeElement).toBe(focused);
    expect(statusText()).toBe("");
    expect(server.lists()).toBe(2);
  });
});
