import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { album, json, open, pageOf, photo } from "./albums-helpers.ts";

const BUCKETS = "/api/photos/v1/timeline/buckets";
const MONTH = `${BUCKETS}/2026-07`;

/** A timeline of one month that answers `If-None-Match` as the server does. */
function timeline() {
  const held = { photos: [photo(1)] };
  const app = open("/", {
    timeline: (url) => {
      const tag = `"${String(held.photos.length)}"`;
      if (url.pathname === MONTH) return json({ items: held.photos }, { headers: { etag: tag } });
      return undefined;
    },
    other: (url, init) => {
      if (url.pathname !== BUCKETS) return undefined;
      const tag = `"${String(held.photos.length)}"`;
      if (new Headers(init?.headers).get("if-none-match") === tag)
        return new Response(null, { status: 304 });
      return json(
        { buckets: [{ key: "2026-07", count: held.photos.length, etag: tag }] },
        { headers: { etag: tag } },
      );
    },
  });
  const asked = (path: string) => app.requests.filter((request) => request.split("?")[0] === path);
  return { app, held, asked };
}

const tiles = () =>
  within(screen.getByRole("listbox", { name: "Photo timeline" })).getAllByRole("option");

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("An open Photos window", () => {
  it("shows_a_new_photo_in_the_timeline_within_a_minute", async () => {
    const { held } = timeline();
    await waitFor(() => {
      expect(tiles()).toHaveLength(1);
    });

    held.photos = [photo(2), photo(1)];
    await vi.advanceTimersByTimeAsync(60_000);

    await waitFor(() => {
      expect(tiles()).toHaveLength(2);
    });
  });

  it("asks_only_for_the_month_list_when_nothing_changed", async () => {
    const { asked } = timeline();
    await waitFor(() => {
      expect(tiles()).toHaveLength(1);
    });
    const months = asked(MONTH).length;
    const lists = asked(BUCKETS).length;

    await vi.advanceTimersByTimeAsync(60_000);

    expect(asked(BUCKETS)).toHaveLength(lists + 1);
    expect(asked(MONTH)).toHaveLength(months);
  });

  it("marks_a_shared_album_that_got_photos_while_the_list_was_open", async () => {
    let added = 0;
    open("/albums", {
      albums: (url) =>
        url.searchParams.get("filter") === "shared"
          ? pageOf([album(2, { role: "viewer", shared: true, new_count: added })])
          : pageOf([album(1)]),
    });
    await screen.findByRole("button", { name: /Album 1/ });

    added = 4;
    await vi.advanceTimersByTimeAsync(60_000);

    await waitFor(() => {
      expect(screen.getByRole("button", { name: /^Shared with me/ }).textContent).toMatch(
        /1\s*new/,
      );
    });
  });

  it("shows_a_new_album_of_the_member_without_a_reload", async () => {
    let own = [album(1)];
    open("/albums", {
      albums: (url) => pageOf(url.searchParams.get("filter") === "shared" ? [] : own),
    });
    await screen.findByRole("button", { name: /Album 1/ });

    own = [album(3), album(1)];
    await vi.advanceTimersByTimeAsync(60_000);

    expect(await screen.findByRole("button", { name: /Album 3/ })).not.toBeNull();
  });
});

describe("Shared with me while the server is failing", () => {
  it("keeps_the_problem_and_its_focused_retry_through_a_timed_check", async () => {
    let reads = 0;
    open("/albums", {
      albums: (url) => {
        if (url.searchParams.get("filter") !== "shared") return pageOf([]);
        reads += 1;
        return reads === 1
          ? json({ title: "Down", status: 503 }, { status: 503 })
          : new Promise<Response>(() => undefined);
      },
    });
    await fireEvent.click(await screen.findByRole("button", { name: /^Shared with me/ }));
    const retry = await screen.findByRole("button", { name: /try again|retry/i });
    retry.focus();

    await vi.advanceTimersByTimeAsync(60_000);

    expect(retry.isConnected).toBe(true);
    expect(document.activeElement).toBe(retry);
  });
});
