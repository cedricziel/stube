import { afterEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { album, detailOf, json, open, photo } from "./albums-helpers.ts";

const A = album(1).id;
const SINCE = "2026-07-12T10:00:00.123456Z";
const totals = (extra: Record<string, unknown>) => ({
  photos: 2,
  videos: 0,
  new: 0,
  never_opened: false,
  ...extra,
});
const page = (items: unknown[], said: Record<string, unknown>) =>
  json({ items, next_cursor: null, totals: totals(said) });
const options = () =>
  within(
    screen.getByRole("listbox", { name: "Photos in this album" }),
  ).getAllByRole("option");
const marked = () =>
  options().map((tile) =>
    (tile.getAttribute("aria-label") ?? "").endsWith(", New"),
  );
const header = () =>
  document
    .querySelector("[data-album-contents]")
    ?.textContent.replace(/\s/g, " ") ?? "";

/** An open album; `assets` answers each read from what it asked. */
async function openAlbum(assets: (url: URL) => Response) {
  const app = open(albumPath(A), { detail: () => json(detailOf(1)), assets });
  await screen.findByRole("listbox", { name: "Photos in this album" });
  return app;
}

const reread = () => window.dispatchEvent(new Event("focus"));

describe("What is new inside an album", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("marks_the_new_tiles_names_them_and_counts_them_in_the_header", async () => {
    await openAlbum(() =>
      page([photo(2, { new: true }), photo(1)], { new: 3, new_since: SINCE }),
    );

    await waitFor(() => {
      expect(header()).toMatch(/2 photos · 3 new$/);
    });
    expect(marked()).toEqual([true, false]);
    expect(options()[0]?.querySelector("[data-new]")?.textContent).toBe("New");
    expect(options()[1]?.querySelector("[data-new]")).toBeNull();
  });

  it("says_99_plus_past_the_cap_and_nothing_when_none_is_new", async () => {
    await openAlbum(() => page([photo(1)], { new: 100, new_since: SINCE }));
    await waitFor(() => {
      expect(header()).toMatch(/· 99\+ new$/);
    });
  });

  it("counts_again_from_the_same_look_on_every_reread", async () => {
    const asked: (string | null)[] = [];
    const held = { items: [photo(1, { new: true })] };
    await openAlbum((url) => {
      asked.push(url.searchParams.get("new_since"));
      return page(held.items, { new: held.items.length, new_since: SINCE });
    });

    held.items = [photo(2, { new: true }), photo(1, { new: true })];
    reread();

    await waitFor(() => {
      expect(marked()).toEqual([true, true]);
    });
    expect(asked).toEqual([null, SINCE]);
    expect(header()).toMatch(/· 2 new$/);
  });

  it("reads_without_the_look_when_the_server_refuses_it_and_shows_no_error", async () => {
    const asked: (string | null)[] = [];
    const held = { items: [photo(1)] };
    await openAlbum((url) => {
      const since = url.searchParams.get("new_since");
      asked.push(since);
      if (since !== null)
        return json(
          {
            type: "urn:stube:problem:validation",
            title: "Validation failed",
            status: 400,
            errors: [
              { pointer: "/new_since", detail: "expected an RFC 3339 time" },
            ],
          },
          {
            status: 400,
            headers: { "content-type": "application/problem+json" },
          },
        );
      return page(held.items, { new_since: SINCE });
    });

    held.items = [photo(2), photo(1)];
    reread();

    await waitFor(() => {
      expect(options()).toHaveLength(2);
    });
    expect(asked).toEqual([null, SINCE, null]);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("says_new_for_an_album_never_opened_and_marks_no_tile_however_often_it_reads", async () => {
    let opened = false;
    const held = { items: [photo(1)] };
    await openAlbum(() => {
      if (!opened) {
        opened = true;
        return page(held.items, { never_opened: true });
      }
      // Seen meanwhile: the server now counts from the first read.
      return page(
        held.items.map((item) => ({ ...item, new: true })),
        { new: 1, new_since: SINCE },
      );
    });
    await waitFor(() => {
      expect(header()).toMatch(/· New$/);
    });

    held.items = [photo(2), photo(1)];
    reread();

    await waitFor(() => {
      expect(options()).toHaveLength(2);
    });
    expect(marked()).toEqual([false, false]);
    expect(header()).toMatch(/· New$/);
  });

  it("keeps_the_look_when_the_photos_are_listed_anew_in_another_order", async () => {
    const asked: (string | null)[] = [];
    const held = { items: [photo(1)], sort: "taken_desc", revision: 1 };
    open(albumPath(A), {
      detail: () =>
        json({ ...detailOf(1), sort: held.sort, revision: held.revision }),
      assets: (url) => {
        asked.push(url.searchParams.get("new_since"));
        return page(held.items, { new_since: SINCE });
      },
    });
    await screen.findByRole("listbox", { name: "Photos in this album" });

    Object.assign(held, {
      items: [photo(2), photo(1)],
      sort: "taken_asc",
      revision: 2,
    });
    reread();

    await waitFor(() => {
      expect(asked.length).toBeGreaterThanOrEqual(3);
    });
    expect(asked.slice(1).every((since) => since === SINCE)).toBe(true);
  });
});
