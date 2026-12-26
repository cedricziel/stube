import { afterEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { album, detailOf, json, open, photo } from "./albums-helpers.ts";

const A = album(1).id;
const page = (items: unknown[]) => json({ items, next_cursor: null });
const options = () => within(screen.getByRole("listbox", { name: "Photos in this album" })).getAllByRole("option");

/** An open album whose photos are whatever `held` has at the time of the read. */
async function openAlbum(held: { photos: unknown[] }) {
  const app = open(albumPath(A), { detail: () => json(detailOf(1)), assets: () => page(held.photos) });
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
    ["429", () => json({ type: "urn:stube:problem:rate-limited", title: "Too many requests", status: 429 }, { status: 429 })],
    ["503", () => json({ type: "urn:stube:problem:internal", title: "Unavailable", status: 503 }, { status: 503 })],
  ])("a_failed_quiet_read_says_nothing_and_keeps_the_photos (%s)", async (_, fail) => {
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
    expect(screen.queryByText(/Unavailable|Too many requests|could not/)).toBeNull();
  });

  it("asks_nothing_while_the_page_is_hidden", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const app = await openAlbum({ photos: [photo(1)] });
    vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");

    await vi.advanceTimersByTimeAsync(90_000);
    window.dispatchEvent(new Event("focus"));

    expect(app.photoRequests()).toHaveLength(1);
  });
});
