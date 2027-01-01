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

/** The owner's album of photos 1..3; a removal waits for `release`, then answers as the server does. */
async function openAlbum(width: number) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: `/albums/${encodeURIComponent(ALBUM)}`,
  });
  const present = [1, 2, 3];
  const posts: string[] = [];
  let release: () => void = () => undefined;
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  ctx.api.fetch = async (target, init) => {
    const url = new URL(target, location.origin);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return json({ buckets: [] });
    if (
      url.pathname === `/api/photos/v1/albums/${UUID}/assets/remove` &&
      init?.method === "POST"
    ) {
      posts.push(typeof init.body === "string" ? init.body : "");
      await gate;
      const wanted = (JSON.parse(posts.at(-1) ?? "{}") as { assets: string[] })
        .assets;
      for (const asset of wanted)
        present.splice(
          present.findIndex((n) => id(n) === asset),
          1,
        );
      return json({ removed: wanted, skipped: [] });
    }
    if (url.pathname.endsWith("/assets"))
      return json({ items: present.map(photo), next_cursor: null });
    if (/\/albums\/[^/]+$/.test(url.pathname))
      return json({
        id: ALBUM,
        title: "Summer",
        description: "",
        cover: null,
        sort: "taken_desc",
        revision: 1,
        role: "owner",
        updated_at: "2026-07-12T10:00:00Z",
      });
    return json({ items: [], next_cursor: null });
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  return {
    posts,
    release: () => {
      release();
    },
  };
}

const tiles = () => [
  ...document.querySelectorAll<HTMLElement>('[role="listbox"] [role="option"]'),
];
const viewer = () => document.querySelector<HTMLDialogElement>("dialog[open]");
const button = (name: string) => {
  const found = [
    ...(viewer()?.querySelectorAll<HTMLButtonElement>("button") ?? []),
  ].find(
    // The narrow and the wide form of an action are both there; only one of them is shown.
    (b) =>
      (b.getAttribute("aria-label") ?? b.textContent.trim()) === name &&
      b.checkVisibility(),
  );
  if (!found) throw new Error(`no ${name} button`);
  return found;
};
const status = () =>
  viewer()?.querySelector('[role="status"]')?.textContent ?? "";

describe.each([
  ["phone 320", 320],
  ["phone 414", 414],
  ["desktop 1280", 1280],
])("Remove from album in the viewer at %s", (_, width) => {
  it("the_labelled_button_fits_the_actions_row_and_a_pending_removal_is_heard_in_the_viewer", async () => {
    const server = await openAlbum(width);
    await waitFor(() => {
      expect(tiles()).toHaveLength(3);
    });
    const second = tiles()[1];
    if (!second) throw new Error("no second photo");
    await userEvent.click(second);
    await waitFor(() => {
      expect(viewer()).not.toBeNull();
    });

    // On a phone the action is behind "More".
    if (width < 496) {
      await waitFor(() => {
        expect(button("More").getBoundingClientRect().height).toBeGreaterThan(
          0,
        );
      });
      await userEvent.click(button("More"));
    }
    const remove = button("Remove from album");
    const box = remove.getBoundingClientRect();
    expect(box.left).toBeGreaterThanOrEqual(0);
    expect(box.right).toBeLessThanOrEqual(window.innerWidth);
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(
      window.innerWidth,
    );
    expect(viewer()?.scrollWidth).toBeLessThanOrEqual(
      viewer()?.clientWidth ?? 0,
    );
    expect(remove.textContent.trim()).toBe("Remove from album");

    await userEvent.click(remove);
    await waitFor(() => {
      expect(server.posts).toHaveLength(1);
    });
    await userEvent.click(button("Next photo"));
    const next = button("Next photo");
    next.focus();
    server.release();

    await waitFor(() => {
      expect(tiles()).toHaveLength(2);
    });
    await waitFor(() => {
      expect(status()).toBe(
        "Removed from this album. It's still in your library.",
      );
    });
    expect(viewer()?.getAttribute("aria-labelledby")).not.toBeNull();
    expect(document.activeElement).toBe(next);
    expect(server.posts).toHaveLength(1);
  });
});
