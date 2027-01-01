import { afterEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { album, detailOf, json, open, photo } from "./albums-helpers.ts";
import { hasMore, nearEnd } from "./near-end.ts";

const A = album(1).id;
const page = (items: unknown[]) => json({ items, next_cursor: null });
const options = () =>
  within(
    screen.getByRole("listbox", { name: "Photos in this album" }),
  ).getAllByRole("option");

/** An open album whose photos are whatever `held` has at the time of the read. */
async function openAlbum(held: { photos: unknown[] }) {
  const app = open(albumPath(A), {
    detail: () => json(detailOf(1)),
    assets: () => page(held.photos),
  });
  await screen.findByRole("listbox", { name: "Photos in this album" });
  return app;
}

describe("An open album", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("shows_new_photos_by_itself", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const held = { photos: [photo(1)] };
    await openAlbum(held);

    held.photos = [photo(2), photo(1)];
    await vi.advanceTimersByTimeAsync(30_000);

    await waitFor(() => {
      expect(options()).toHaveLength(2);
    });
  });

  it("reads_again_when_the_window_gets_focus", async () => {
    const held = { photos: [photo(1)] };
    await openAlbum(held);

    held.photos = [photo(2), photo(1)];
    window.dispatchEvent(new Event("focus"));

    await waitFor(() => {
      expect(options()).toHaveLength(2);
    });
  });

  it.each([
    ["offline", () => Promise.reject(new TypeError("Failed to fetch"))],
    [
      "429",
      () =>
        json(
          {
            type: "urn:stube:problem:rate-limited",
            title: "Too many requests",
            status: 429,
          },
          { status: 429 },
        ),
    ],
    [
      "503",
      () =>
        json(
          {
            type: "urn:stube:problem:internal",
            title: "Unavailable",
            status: 503,
          },
          { status: 503 },
        ),
    ],
  ])(
    "a_failed_quiet_read_says_nothing_and_keeps_the_photos (%s)",
    async (_, fail) => {
      let failing = false;
      const app = open(albumPath(A), {
        detail: () => json(detailOf(1)),
        assets: () => (failing ? fail() : page([photo(1)])),
      });
      await screen.findByRole("listbox", { name: "Photos in this album" });

      failing = true;
      window.dispatchEvent(new Event("focus"));
      await waitFor(() => {
        expect(app.photoRequests()).toHaveLength(2);
      });
      await new Promise((resolve) => setTimeout(resolve, 50));

      expect(options()).toHaveLength(1);
      expect(screen.queryByRole("alert")).toBeNull();
      expect(
        screen.queryByText(/Unavailable|Too many requests|could not/),
      ).toBeNull();
    },
  );

  it("asks_nothing_while_the_page_is_hidden", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const app = await openAlbum({ photos: [photo(1)] });
    vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");

    await vi.advanceTimersByTimeAsync(90_000);
    window.dispatchEvent(new Event("focus"));

    expect(app.photoRequests()).toHaveLength(1);
  });
});

describe("A long album that is open", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });
  const ids = () => options().map((option) => Number(option.id.slice(-4)));
  const range = (from: number, to: number) =>
    Array.from({ length: to - from + 1 }, (_, at) => from + at);
  /** Newest first, `size` to a page; a cursor names the photo the page before ended on. */
  const pages = (held: { numbers: number[] }, size: number) => (url: URL) => {
    const after = url.searchParams.get("cursor");
    const rest =
      after === null
        ? held.numbers
        : held.numbers.filter((n) => n < Number(after));
    const shown = rest.slice(0, size);
    const totals = {
      photos: held.numbers.length,
      videos: 0,
      new: 0,
      never_opened: false,
    };
    return json({
      items: shown.map((n) => photo(n)),
      next_cursor: rest.length > size ? String(shown.at(-1)) : null,
      ...(after === null ? { totals } : {}),
    });
  };
  async function openLong(held: { numbers: number[] }) {
    const app = open(albumPath(A), {
      detail: () => json(detailOf(1)),
      assets: pages(held, 3),
    });
    await screen.findByRole("listbox", { name: "Photos in this album" });
    nearEnd();
    await waitFor(() => {
      expect(options()).toHaveLength(6);
    });
    return app;
  }

  it("shows_what_others_added_and_took_out_once_and_without_a_gap", async () => {
    const held = { numbers: range(1, 9).reverse() };
    await openLong(held);
    expect(ids()).toEqual([9, 8, 7, 6, 5, 4]);

    held.numbers = [11, 10, 9, 7, 6, 5, 4, 3, 2, 1];
    window.dispatchEvent(new Event("focus"));

    await waitFor(() => {
      expect(ids().slice(0, 6)).toEqual([11, 10, 9, 7, 6, 5]);
    });
    while (hasMore()) {
      const before = options().length;
      nearEnd();
      await waitFor(() => {
        expect(options().length).toBeGreaterThan(before);
      });
    }
    expect(ids()).toEqual(held.numbers);
  });

  it("reads_only_the_first_page_on_a_timed_look_that_finds_nothing", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const held = { numbers: range(1, 9).reverse() };
    const app = await openLong(held);
    const before = app.photoRequests().length;

    await vi.advanceTimersByTimeAsync(30_000);
    expect(app.photoRequests()).toHaveLength(before + 1);

    held.numbers = held.numbers.filter((n) => n !== 5);
    await vi.advanceTimersByTimeAsync(30_000);
    await waitFor(() => {
      expect(ids()).not.toContain(5);
    });
  });
});
