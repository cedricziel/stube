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
const FILE = "stube:files:file:00000000-0000-7000-8000-000000000009";
const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag: '"x"' },
  });

async function open(
  route: string,
  role = "owner",
  read: () => Response | Promise<Response> = () =>
    json({ state: "ready", source: { file: FILE } }),
  may = true,
  first: object = {},
) {
  await page.viewport(1280, 800);
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route,
  });
  const writes: { path: string; body: unknown }[] = [];
  const reads: string[] = [];
  const opened: unknown[] = [];
  ctx.objects.open = (target) => {
    opened.push(target);
    return Promise.resolve();
  };
  ctx.api.fetch = (target, init) => {
    const url = new URL(target, location.origin);
    if (url.pathname === "/api/v1/authz/check")
      return Promise.resolve(json({ allowed: may }));
    if (url.pathname === "/api/v1/share-links")
      return Promise.resolve(json({ items: [], next_cursor: null }));
    if (init?.method && init.method !== "GET") {
      const body = JSON.parse(
        typeof init.body === "string" ? init.body : "null",
      ) as unknown;
      writes.push({ path: url.pathname, body });
      return Promise.resolve(
        json({ results: [{ status: "updated" }], removed: [], skipped: [] }),
      );
    }
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(
        json({ buckets: [{ key: "2026-07", count: 2, etag: '"a"' }] }),
      );
    if (url.pathname.includes("/timeline/buckets/"))
      return Promise.resolve(
        json({ items: [{ ...photo(1), ...first }, photo(2)] }),
      );
    if (url.pathname.endsWith("/assets"))
      return Promise.resolve(
        json({
          items: [{ ...photo(1), ...first }, photo(2)],
          next_cursor: null,
        }),
      );
    if (/\/v1\/assets\/[^/]+$/.test(url.pathname)) {
      reads.push(url.pathname);
      return Promise.resolve(read());
    }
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
  const toasts: string[] = [];
  ctx.toast = (message) => {
    toasts.push(message);
  };
  const handle = mount(element, ctx);
  element.style.height = "100vh";
  mounted.push(() => void handle.unmount());
  await waitFor(() => {
    expect(tiles()).toHaveLength(2);
  });
  return {
    writes,
    toasts,
    reads,
    opened,
    close: () => {
      ctx.window.close();
    },
  };
}

const tiles = () => [
  ...document.querySelectorAll<HTMLElement>('[role="listbox"] [role="option"]'),
];
const tile = (n: number) => {
  const found = tiles()[n];
  if (!found) throw new Error("no tile");
  return found;
};
const listbox = () => tile(0).closest<HTMLElement>('[role="listbox"]');
const menu = () =>
  document.querySelector<HTMLElement>('[role="menu"]:popover-open');
const offered = () =>
  [...(menu()?.querySelectorAll('[role="menuitem"]') ?? [])].map((each) =>
    each.textContent.replace(/\s+/g, " ").trim(),
  );
const picked = () =>
  tiles().flatMap((each, n) =>
    each.getAttribute("aria-selected") === "true" ? [n] : [],
  );
async function select(...wanted: number[]) {
  const toggle = [...document.querySelectorAll("button")].find(
    (each) => each.textContent.trim() === "Select",
  );
  if (!toggle) throw new Error("no Select");
  await userEvent.click(toggle);
  for (const n of wanted) await userEvent.click(tile(n));
}
const rightClick = (n: number) => userEvent.click(tile(n), { button: "right" });
const choose = async (name: RegExp) => {
  const found = [
    ...(menu()?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? []),
  ].find((each) => name.test(each.textContent));
  if (!found) throw new Error("not offered");
  await userEvent.click(found);
};

describe("The menu of an item", () => {
  it("offers_the_timeline_actions_and_favourites_that_item_alone", async () => {
    const { writes } = await open("/");

    await rightClick(1);

    expect(offered()).toEqual([
      "Open Enter",
      "Select",
      "Add to album",
      "Favourite F",
      "Archive",
      "Share link",
      "Show in Files",
    ]);
    await choose(/^\s*Favourite/);
    await waitFor(() => {
      expect(writes).toEqual([
        {
          path: "/api/photos/v1/assets/state",
          body: { assets: [photo(2).id], favourite: true },
        },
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
    const touch = {
      pointerType: "touch",
      clientX: at.x + 10,
      clientY: at.y + 10,
      bubbles: true,
    };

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

  it("starts_a_selection_with_that_item", async () => {
    await open("/");

    await rightClick(1);
    await choose(/Select/);

    expect(picked()).toEqual([1]);
    expect(document.activeElement).toBe(listbox());
  });

  it("acts_on_the_whole_selection_from_an_item_inside_it", async () => {
    const { writes } = await open("/");
    await select(0, 1);

    await rightClick(0);

    expect(menu()?.getAttribute("aria-label")).toBe("Actions for 2 photos");
    expect(offered()).toEqual([
      "Add to album",
      "Favourite",
      "Archive",
      "Download",
    ]);
    expect(picked()).toEqual([0, 1]);
    await choose(/Favourite/);
    await waitFor(() => {
      expect(writes.map((each) => each.body)).toEqual([
        { assets: [photo(1).id, photo(2).id], favourite: true },
      ]);
    });
  });

  it("acts_on_the_item_alone_outside_the_selection_and_keeps_that", async () => {
    const { writes } = await open("/");
    await select(0);

    await rightClick(1);

    expect(menu()?.getAttribute("aria-label")).toBe("Photo actions");
    await choose(/Favourite/);
    await waitFor(() => {
      expect(writes.map((each) => each.body)).toEqual([
        { assets: [photo(2).id], favourite: true },
      ]);
    });
    expect(picked()).toEqual([0]);
  });

  it("says_that_one_photo_was_archived", async () => {
    const { writes, toasts } = await open("/");

    await rightClick(0);
    await choose(/Archive/);

    await waitFor(() => {
      expect(toasts).toEqual(["Archived 1 photo"]);
    });
    expect(writes.map((each) => each.body)).toEqual([
      { assets: [photo(1).id], archived: true },
    ]);
  });

  it("escape_closes_the_menu_and_keeps_the_selection_in_an_album", async () => {
    await open(`/albums/${encodeURIComponent(ALBUM)}`);
    await select(0);

    await rightClick(0);
    expect(offered()).toContain("Remove from album");
    await userEvent.keyboard("{Escape}");

    expect(menu()).toBeNull();
    expect(picked()).toEqual([0]);
  });

  it("offers_cover_and_removal_in_an_album_of_ones_own", async () => {
    const { writes } = await open(`/albums/${encodeURIComponent(ALBUM)}`);

    await rightClick(0);

    expect(offered()).toEqual([
      "Open Enter",
      "Select",
      "Set as album cover",
      "Add to album",
      "Favourite F",
      "Share link",
      "Show in Files",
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

  it.each(["/", `/albums/${encodeURIComponent(ALBUM)}`])(
    "shows_the_file_of_that_photo_at_%s_and_reads_it_only_then",
    async (route) => {
      const { reads, opened, toasts } = await open(route);
      await rightClick(1);
      expect(reads).toEqual([]);

      await choose(/Show in Files/);

      await waitFor(() => {
        expect(opened).toEqual([FILE]);
      });
      expect(reads).toEqual([
        "/api/photos/v1/assets/00000000-0000-7000-8000-000000000002",
      ]);
      expect(toasts).toEqual([]);
    },
  );

  it.each([
    ["the_read_fails", "/", () => new Response(null, { status: 500 })],
    ["no_file_is_named", "/", () => json({ source: null })],
    [
      "the_read_fails_in_an_album",
      `/albums/${encodeURIComponent(ALBUM)}`,
      () => new Response(null, { status: 500 }),
    ],
  ])("says_so_and_stays_when_%s", async (_, route, read) => {
    const { opened, toasts } = await open(route, "owner", read);
    await rightClick(0);

    await choose(/Show in Files/);

    await waitFor(() => {
      expect(toasts).toEqual(["Files couldn't open this file"]);
    });
    expect(opened).toEqual([]);
    expect(tiles()).toHaveLength(2);
  });

  it("opens_nothing_once_its_window_is_closed", async () => {
    let answer: (response: Response) => void = () => undefined;
    const { opened, toasts, close } = await open(
      "/",
      "owner",
      () =>
        new Promise<Response>((resolve) => {
          answer = resolve;
        }),
    );
    await rightClick(0);
    await choose(/Show in Files/);
    close();
    await new Promise((resolve) => setTimeout(resolve, 20));
    answer(json({ source: { file: FILE } }));

    await new Promise((resolve) => setTimeout(resolve, 100));
    expect(opened).toEqual([]);
    expect(toasts).toEqual([]);
  });

  const linkDialog = () =>
    waitFor(() => {
      const found = document.querySelector<HTMLElement>("dialog[open]");
      if (!found?.textContent.includes("Share link"))
        throw new Error("no dialog");
      return found;
    });

  it.each(["/", `/albums/${encodeURIComponent(ALBUM)}`])(
    "shares_that_photo_by_link_at_%s",
    async (route) => {
      await open(route);
      await rightClick(1);
      await choose(/Share link/);

      const dialog = await linkDialog();
      await waitFor(() => {
        expect(dialog.textContent).toContain("a smaller copy");
        expect(dialog.textContent).toContain("Create link");
      });
      await userEvent.keyboard("{Escape}");
      await waitFor(() => {
        expect(document.activeElement).toBe(listbox());
      });
    },
  );

  it("says_that_a_photo_may_not_be_shared_and_makes_no_link", async () => {
    await open("/", "owner", undefined, false);
    await rightClick(0);
    await choose(/Share link/);

    const dialog = await linkDialog();
    await waitFor(() => {
      expect(dialog.textContent).toContain(
        "You can't share this photo by link.",
      );
    });
    expect(dialog.textContent).not.toContain("Create link");
  });

  it.each(["/", `/albums/${encodeURIComponent(ALBUM)}`])(
    "offers_no_link_for_a_video_at_%s",
    async (route) => {
      await open(route, "owner", undefined, true, { kind: "video" });
      await rightClick(0);

      expect(offered()).not.toContain("Share link");
      expect(offered()).toContain("Show in Files");
    },
  );
});
