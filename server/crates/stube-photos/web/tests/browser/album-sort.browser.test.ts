import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

// The page and its dialog load when they are opened, which a busy machine does slowly.
beforeAll(async () => {
  await Promise.all([
    import("../../src/AlbumDetail.svelte"),
    import("../../src/EditAlbumDialog.svelte"),
  ]);
});
import { editButton, editOpener, pressEdit } from "./album-head.ts";

const ID = "stube:photos:album:00000000-0000-7000-8000-000000000001";
const UUID = "00000000-0000-7000-8000-000000000001";
/** What each sort puts first: the photos by number. */
const ORDER: Record<string, readonly number[]> = {
  taken_desc: [4, 3, 2, 1],
  taken_asc: [1, 2, 3, 4],
  added_desc: [3, 1, 4, 2],
};

const json = (body: unknown, init: ResponseInit = {}) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json" },
    ...init,
  });
const photo = (n: number) => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  taken_local: "2026-07-12 10:00:00.0",
  w: 320,
  h: 240,
  kind: "photo",
  favourite: false,
  archived: false,
  has_motion: false,
  thumbhash: null,
  thumb_v: "1",
});

const mounted: (() => void)[] = [];
afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

/** The album's screen at this width, over a server that lists photos in the album's sort. */
async function openAt(width: number, pageSize = 10) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: `/albums/${encodeURIComponent(ID)}`,
  });
  const state = {
    title: "Album 1",
    description: "By the sea",
    sort: "taken_desc",
    revision: 1,
  };
  const patches: { ifMatch: string | null; raw: string }[] = [];
  ctx.api.fetch = (target, init) => {
    const url = new URL(target, location.origin);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(json({ buckets: [] }));
    if (url.pathname === "/api/photos/v1/albums")
      return Promise.resolve(json({ items: [], next_cursor: null }));
    if (
      url.pathname === "/api/photos/v1/assets/state" &&
      init?.method === "POST"
    )
      return Promise.resolve(
        json({ results: [{ id: "x", status: "updated" }] }),
      );
    if (
      url.pathname.startsWith("/api/photos/v1/assets/") &&
      url.pathname !== "/api/photos/v1/assets/state"
    ) {
      return Promise.resolve(
        json({
          id: decodeURIComponent(url.pathname.split("/").pop() ?? ""),
          kind: "photo",
          file_name: "p.jpg",
          taken_local: "2026-07-12 10:00:00.0",
          tz_offset_min: null,
          sources: { taken: "exif" },
          camera: {
            make: null,
            model: null,
            lens: null,
            f_number: null,
            exposure_s: null,
            iso: null,
            focal_mm: null,
          },
          description: null,
          width: 320,
          height: 240,
          duration_ms: null,
        }),
      );
    }
    if (url.pathname.endsWith("/assets")) {
      // A cursor belongs to the sort it was made in: another sort refuses it, as the server does.
      const cursor = url.searchParams.get("cursor");
      const [made, at] =
        cursor === null ? [state.sort, "0"] : cursor.split(":").slice(1);
      if (made !== state.sort)
        return Promise.resolve(
          json(
            {
              type: "urn:stube:problem:validation",
              title: "Validation failed",
              status: 400,
              errors: [
                {
                  pointer: "/cursor",
                  detail: "That cursor is for another sort",
                },
              ],
            },
            {
              status: 400,
              headers: { "content-type": "application/problem+json" },
            },
          ),
        );
      const from = Number(at);
      const order = ORDER[state.sort] ?? [];
      return Promise.resolve(
        json({
          items: order.slice(from, from + pageSize).map(photo),
          next_cursor:
            from + pageSize < order.length
              ? `c:${state.sort}:${String(from + pageSize)}`
              : null,
        }),
      );
    }
    if (!url.pathname.endsWith(UUID)) return Promise.resolve(json({}));
    const read = () => ({
      id: ID,
      ...state,
      cover: null,
      role: "owner",
      updated_at: "2026-07-12T10:00:00Z",
    });
    if (init?.method !== "PATCH") return Promise.resolve(json(read()));
    const sent = {
      ifMatch: new Headers(init.headers).get("if-match"),
      raw: typeof init.body === "string" ? init.body : "",
    };
    patches.push(sent);
    Object.assign(state, JSON.parse(sent.raw) as object);
    state.revision += 1;
    return Promise.resolve(json(read()));
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  return { state, patches };
}

const dialogEl = () =>
  document.querySelector<HTMLDialogElement>("dialog[open]");
const combobox = () => page.getByRole("combobox", { name: "Sort photos" });
const comboboxEl = () => combobox().element() as HTMLElement;
const listboxEl = () =>
  document.querySelector<HTMLElement>("[role=listbox][aria-labelledby]");
const tiles = (): number[] =>
  [
    ...document.querySelectorAll<HTMLElement>(
      '[aria-label="Photos in this album"] [role=option]',
    ),
  ].map((tile) => Number(tile.id.slice(-12)));
const focusedText = () => (document.activeElement?.textContent ?? "").trim();
const settle = () => new Promise((resolve) => setTimeout(resolve, 80));
const closed = () =>
  waitFor(() => {
    expect(dialogEl()).toBeNull();
  });

async function openDialog() {
  await waitFor(
    () => {
      expect(() => editButton().element()).not.toThrow();
    },
    { timeout: 10_000 },
  );
  await waitFor(() => {
    expect(tiles()).toEqual([4, 3, 2, 1]);
  });
  await pressEdit();
  await waitFor(() => {
    expect(dialogEl()).not.toBeNull();
  });
}

/** Moves focus to the select by the keyboard, as a member would: from the title, two Tabs. */
async function focusSelect() {
  await page.getByRole("textbox", { name: "Title" }).click();
  await userEvent.tab();
  await userEvent.tab();
  expect(document.activeElement).toBe(comboboxEl());
}

describe.each([
  ["desktop", 1280],
  ["phone", 414],
  ["narrow phone", 320],
])("The sort select on %s", (_name, width) => {
  it("the_keyboard_alone_chooses_a_sort_saves_it_and_the_photos_come_in_the_new_order", async () => {
    const { patches, state } = await openAt(width);
    await openDialog();
    await focusSelect();
    expect(focusedText()).toBe("Newest taken first");

    await userEvent.keyboard("{ArrowDown}");
    expect(comboboxEl().getAttribute("aria-expanded")).toBe("true");
    await userEvent.keyboard("{ArrowDown}{Enter}");
    // The choice closes the list and leaves focus on the select.
    expect(comboboxEl().getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(comboboxEl());
    expect(focusedText()).toBe("Oldest taken first");
    await userEvent.tab();
    await userEvent.tab();
    expect(focusedText()).toBe("Save");
    await userEvent.keyboard("{Enter}");

    await closed();
    expect(patches).toEqual([{ ifMatch: '"1"', raw: '{"sort":"taken_asc"}' }]);
    expect(state.sort).toBe("taken_asc");
    await waitFor(() => {
      expect(tiles()).toEqual([1, 2, 3, 4]);
    });
    const opener = document.activeElement as HTMLElement;
    expect(opener.getAttribute("aria-label") ?? opener.textContent.trim()).toBe(
      editOpener(width),
    );
  });

  it("escape_closes_the_open_list_first_and_the_dialog_only_on_the_next_press", async () => {
    const { patches } = await openAt(width);
    await openDialog();
    await focusSelect();
    await userEvent.keyboard("{ArrowDown}");
    expect(listboxEl()).not.toBeNull();

    await userEvent.keyboard("{Escape}");

    expect(listboxEl()).toBeNull();
    expect(dialogEl()).not.toBeNull();
    expect(document.activeElement).toBe(comboboxEl());
    await userEvent.keyboard("{Escape}");
    await closed();
    expect(patches).toHaveLength(0);
    expect(tiles()).toEqual([4, 3, 2, 1]);
  });

  it("the_open_list_and_every_option_stay_on_screen_and_the_dialog_does_not_scroll_sideways", async () => {
    await openAt(width);
    await openDialog();
    await focusSelect();

    await userEvent.keyboard("{ArrowDown}");

    const list = listboxEl();
    expect(list).not.toBeNull();
    const box = list?.getBoundingClientRect();
    expect(box?.left).toBeGreaterThanOrEqual(0);
    expect(box?.right).toBeLessThanOrEqual(width);
    expect(box?.bottom).toBeLessThanOrEqual(844);
    for (const option of list?.querySelectorAll<HTMLElement>("[role=option]") ??
      []) {
      // No label is cut off: the longest one fits its row.
      expect(option.scrollWidth).toBeLessThanOrEqual(option.clientWidth);
    }
    const select = comboboxEl().getBoundingClientRect();
    expect(select.left).toBeGreaterThanOrEqual(0);
    expect(select.right).toBeLessThanOrEqual(width);
    expect(dialogEl()?.scrollWidth).toBeLessThanOrEqual(
      dialogEl()?.clientWidth ?? 0,
    );
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
  });

  it("a_pointer_choice_moves_focus_to_the_select_and_choosing_the_albums_own_sort_again_sends_nothing", async () => {
    const { patches } = await openAt(width);
    await openDialog();
    await combobox().click();
    await page.getByRole("option", { name: "Recently added first" }).click();
    expect(focusedText()).toBe("Recently added first");
    await combobox().click();
    await page.getByRole("option", { name: "Newest taken first" }).click();
    await page.getByRole("button", { name: "Save" }).click();

    await closed();
    expect(patches).toHaveLength(0);
    expect(tiles()).toEqual([4, 3, 2, 1]);
  });
});

describe.each([
  ["desktop", 1280],
  ["phone", 414],
])("The photos after the sort changed elsewhere, on %s", (_name, width) => {
  it("archiving_in_the_viewer_when_the_sort_changed_closes_the_viewer_and_the_title_has_the_focus", async () => {
    const { state } = await openAt(width, 2);
    await waitFor(() => {
      expect(tiles()).toEqual([4, 3, 2, 1]);
    });
    // Another device sorts the album by when photos were added.
    Object.assign(state, { sort: "added_desc", revision: 2 });
    await page.getByRole("listbox", { name: "Photos in this album" }).click();
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(document.querySelector("dialog[open]")).not.toBeNull();
    });

    await page
      .getByRole("dialog")
      .getByRole("button", { name: "Archive" })
      .click();

    // Two photos end within a screen, so the next two follow by themselves: only the whole list lasts.
    await waitFor(() => {
      expect(tiles()).toEqual([3, 1, 4, 2]);
    });
    await settle();
    expect(document.querySelector("dialog[open]")).toBeNull();
    expect(document.activeElement).toBe(document.querySelector("h1"));
    expect(document.querySelector("h1")?.textContent).toBe("Album 1");
  });
});
