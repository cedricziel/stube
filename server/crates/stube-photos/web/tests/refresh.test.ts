import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { album, json, open, pageOf, photo, problem } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import {
  albumId,
  backToList,
  countOf,
  held as gate,
  openFirstAlbum,
  removeInViewer,
  server,
  settle,
  titlesShown,
} from "./album-count-helpers.ts";

const BUCKETS = "/api/photos/v1/timeline/buckets";
const MONTH = `${BUCKETS}/2026-07`;

/** A timeline of one month that answers `If-None-Match` as the server does. */
function timeline(monthDown = () => false) {
  const held = { photos: [photo(1)] };
  const app = open("/", {
    timeline: (url) => {
      const tag = `"${String(held.photos.length)}"`;
      if (url.pathname === MONTH && monthDown())
        return problem("Down", 503, "urn:stube:problem:internal");
      if (url.pathname === MONTH)
        return json({ items: held.photos }, { headers: { etag: tag } });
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
  const asked = (path: string) =>
    app.requests.filter((request) => request.split("?")[0] === path);
  return { app, held, asked };
}

const tiles = () =>
  within(screen.getByRole("listbox", { name: "Photo timeline" })).getAllByRole(
    "option",
  );

beforeAll(polyfillDialog);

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
          ? pageOf([
              album(2, { role: "viewer", shared: true, new_count: added }),
            ])
          : pageOf([album(1)]),
    });
    await screen.findByRole("button", { name: /Album 1/ });

    added = 4;
    await vi.advanceTimersByTimeAsync(60_000);

    await waitFor(() => {
      expect(
        screen.getByRole("button", { name: /^Shared with me/ }).textContent,
      ).toMatch(/1\s*new/);
    });
  });

  it("shows_a_new_album_of_the_member_without_a_reload", async () => {
    let own = [album(1)];
    open("/albums", {
      albums: (url) =>
        pageOf(url.searchParams.get("filter") === "shared" ? [] : own),
    });
    await screen.findByRole("button", { name: /Album 1/ });

    own = [album(3), album(1)];
    await vi.advanceTimersByTimeAsync(60_000);

    expect(
      await screen.findByRole("button", { name: /Album 3/ }),
    ).not.toBeNull();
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
    await fireEvent.click(
      await screen.findByRole("button", { name: /^Shared with me/ }),
    );
    const retry = await screen.findByRole("button", {
      name: /try again|retry/i,
    });
    retry.focus();

    const before = reads;
    await vi.advanceTimersByTimeAsync(60_000);

    expect(reads).toBeGreaterThan(before);
    expect(retry.isConnected).toBe(true);
    expect(document.activeElement).toBe(retry);
  });
});

describe("An open window whose read failed", () => {
  it("keeps_the_own_list_current_after_a_count_could_not_be_read", async () => {
    const s = server({
      list: (n) =>
        n === 2
          ? problem("Down", 503, "urn:stube:problem:internal")
          : undefined,
    });
    await openFirstAlbum();
    await removeInViewer(2, 2);
    await backToList();
    await waitFor(() => {
      expect(countOf(1)).toBe("Count unavailable");
    });

    s.setTitle(1, "Renamed elsewhere");
    await vi.advanceTimersByTimeAsync(60_000);

    await waitFor(() => {
      expect(titlesShown()).toEqual(["Renamed elsewhere"]);
    });
    expect(countOf(1)).toBe("2 items");
  });

  it("shows_no_stale_count_for_an_album_that_a_timed_read_brought_first", async () => {
    const late = gate();
    const s = server({
      count: 3,
      list: (n) =>
        n === 1 ? pageOf([album(2)]) : n === 2 ? late.promise : undefined,
    });
    await screen.findByRole("button", { name: /Album 2/ });
    await vi.advanceTimersByTimeAsync(60_000);
    expect(s.lists).toHaveLength(2);

    s.app.ctx.navigate(`/album/${encodeURIComponent(albumId(1))}`);
    await removeInViewer(2, 2);
    s.app.ctx.navigate("/albums");
    await screen.findByRole("heading", { level: 1, name: "Albums" });
    late.resolve(pageOf([album(1, { count: 3 }), album(2)]));
    await settle();

    await waitFor(() => {
      expect(countOf(1)).toBe("2 items");
    });
  });

  it("retries_a_month_in_error_later_without_taking_its_retry_away", async () => {
    let down = false;
    const fake = timeline(() => down);
    await waitFor(() => {
      expect(tiles()).toHaveLength(1);
    });
    down = true;
    fake.held.photos = [photo(2), photo(1)];
    await vi.advanceTimersByTimeAsync(60_000);
    const retry = await screen.findByRole("button", {
      name: /try again|retry/i,
    });
    retry.focus();
    const reads = fake.asked(MONTH).length;

    // The failed check waits twice as long.
    await vi.advanceTimersByTimeAsync(60_000);
    expect(fake.asked(MONTH)).toHaveLength(reads);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(fake.asked(MONTH)).toHaveLength(reads + 1);
    expect(document.activeElement).toBe(retry);

    down = false;
    await vi.advanceTimersByTimeAsync(300_000);
    await waitFor(() => {
      expect(tiles()).toHaveLength(2);
    });
  });

  it("keeps_the_photos_when_coming_back_before_the_connection_does", async () => {
    let down = false;
    const fake = timeline(() => {
      if (down) throw new TypeError("Failed to fetch");
      return false;
    });
    await waitFor(() => {
      expect(tiles()).toHaveLength(1);
    });

    down = true;
    const reads = fake.asked(MONTH).length;
    window.dispatchEvent(new Event("focus"));
    await vi.advanceTimersByTimeAsync(1_000);
    expect(fake.asked(MONTH)).toHaveLength(reads + 1);
    expect(tiles()).toHaveLength(1);
    expect(screen.queryByText("The month could not be loaded")).toBeNull();

    // Another failure over what was kept takes nothing away either.
    await vi.advanceTimersByTimeAsync(5_000);
    expect(fake.asked(MONTH)).toHaveLength(reads + 2);
    expect(tiles()).toHaveLength(1);

    down = false;
    window.dispatchEvent(new Event("online"));
    await vi.advanceTimersByTimeAsync(1_000);
    expect(fake.asked(MONTH)).toHaveLength(reads + 3);
    expect(tiles()).toHaveLength(1);
  });

  it("reads_a_month_in_error_again_as_soon_as_the_connection_is_back", async () => {
    let down = true;
    timeline(() => down);
    await screen.findByRole("button", { name: /try again|retry/i });

    down = false;
    window.dispatchEvent(new Event("online"));
    await vi.advanceTimersByTimeAsync(1_000);

    expect(tiles()).toHaveLength(1);
  });
});
