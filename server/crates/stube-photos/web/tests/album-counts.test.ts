import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor } from "@testing-library/svelte";
import { polyfillDialog } from "./dialog-polyfill.ts";
import {
  album,
  asset,
  detailOf,
  json,
  pageOf,
  problem,
} from "./albums-helpers.ts";
import { picked, removeSelected } from "./album-remove-selection-helpers.ts";
import {
  albumId,
  backToList,
  countOf,
  held,
  openFirstAlbum,
  removeInViewer,
  server,
  settle,
  tileIds,
  tileOf,
  titlesShown,
} from "./album-count-helpers.ts";
import { pageStatus, recordStatus } from "./status.ts";

beforeAll(polyfillDialog);

const said = (status: { stop: () => string[] }): string[] =>
  status.stop().filter((text) => text !== "");
const UPDATING = "Updating count…";
const UNAVAILABLE = "Count unavailable";

describe("The count of an album after photos were removed from it", () => {
  it("a_single_removal_shows_the_servers_count_not_the_count_minus_one_and_never_a_stale_one", async () => {
    // The server's count after the removal is its own to decide: here 9, not 5 - 1.
    const gate = held();
    const s = server({
      count: 5,
      countAfter: () => 9,
      list: (n) => (n === 2 ? gate.promise : undefined),
    });
    await openFirstAlbum();
    expect(s.lists).toHaveLength(1);
    await removeInViewer(2, 2);
    const page = recordStatus(pageStatus());

    await backToList();
    await settle();

    // Until the read that follows the removal has answered, no number is shown for the album.
    expect(countOf(1)).toBe(UPDATING);
    gate.resolve(pageOf([album(1, { count: 9 })]));
    await waitFor(() => {
      expect(countOf(1)).toBe("9 items");
    });
    expect(s.lists).toHaveLength(2);
    expect(document.activeElement).toBe(tileOf(1));
    expect(said(page)).toEqual([]);
  });

  it("a_bulk_removal_with_a_photo_that_was_not_found_shows_the_servers_count", async () => {
    // Two were chosen, one was removed and one was no longer there: the count is not 5 - 2.
    const s = server({
      count: 5,
      countAfter: () => 7,
      photos: [1, 2],
      shown: [1, 2, 3],
    });
    await openFirstAlbum();
    await picked(2, 3);
    await fireEvent.click(removeSelected());
    await waitFor(() => {
      expect(s.removes).toHaveLength(1);
    });
    await settle();

    await backToList();

    await waitFor(() => {
      expect(countOf(1)).toBe("7 items");
    });
  });

  it("a_page_the_member_loaded_stays_and_show_more_continues_without_a_duplicate", async () => {
    const s = server({ albums: 5, pageSize: 2, order: [2, 3, 1, 4, 5] });
    await screen.findByRole("button", { name: "Show more albums" });
    await fireEvent.click(
      screen.getByRole("button", { name: "Show more albums" }),
    );
    await waitFor(() => {
      expect(tileIds()).toHaveLength(4);
    });
    await fireEvent.click(tileOf(1));
    await removeInViewer(1, 1);
    await backToList();
    await waitFor(() => {
      expect(countOf(1)).toBe("2 items");
    });

    // One read found it on the first page; the cursor is the one the loaded pages ended on.
    expect(s.lists).toEqual(["", "c2", ""]);
    await fireEvent.click(
      screen.getByRole("button", { name: "Show more albums" }),
    );
    await waitFor(() => {
      expect(tileIds()).toHaveLength(5);
    });
    expect(s.lists.at(-1)).toBe("c4");
    expect(new Set(tileIds()).size).toBe(5);
    expect(tileIds().sort()).toEqual([1, 2, 3, 4, 5].map(albumId).sort());
  });
});

describe("An older answer and the newer ones", () => {
  it("a_list_read_sent_before_an_album_answer_never_overwrites_its_words", async () => {
    const list = held();
    const detail = held();
    const s = server({
      count: 5,
      countAfter: () => 9,
      list: (n) => (n === 2 ? list.promise : undefined),
      detail: (n) => (n === 2 ? detail.promise : undefined),
    });
    await openFirstAlbum();
    await removeInViewer(2, 2);
    await backToList();
    await waitFor(() => {
      expect(s.lists).toHaveLength(2);
    });

    // The album's own answer comes first, with a new title; the list read, sent before it was
    // applied, still carries the old one and the count.
    detail.resolve(
      json(detailOf(1, { revision: 2, title: "Renamed elsewhere" })),
    );
    await waitFor(() => {
      expect(titlesShown()).toContain("Renamed elsewhere");
    });
    list.resolve(pageOf([album(1, { title: "Album 1", count: 9 })]));

    await waitFor(() => {
      expect(countOf(1)).toBe("9 items");
    });
    expect(titlesShown()).toEqual(["Renamed elsewhere"]);
  });

  it("leaving_the_albums_section_before_a_read_answers_asks_for_nothing_more", async () => {
    const list = held();
    const s = server({
      albums: 6,
      pageSize: 2,
      landsAt: 5,
      list: (n) => (n === 2 ? list.promise : undefined),
    });
    await openFirstAlbum();
    await removeInViewer(1, 1);
    await backToList();
    await waitFor(() => {
      expect(s.lists).toHaveLength(2);
    });

    s.app.ctx.navigate("/");
    await settle();
    list.resolve(pageOf([album(2), album(3)], "c2"));
    await settle();

    expect(s.lists).toHaveLength(2);
  });
});

describe("A count that cannot be had", () => {
  it("a_failed_read_says_the_count_is_unavailable_and_the_next_return_reads_again", async () => {
    const s = server({
      count: 5,
      countAfter: () => 9,
      list: (n) => (n === 2 ? problem("Down", 503) : undefined),
    });
    await openFirstAlbum();
    await removeInViewer(2, 2);
    const page = recordStatus(pageStatus());

    await backToList();
    await waitFor(() => {
      expect(countOf(1)).toBe(UNAVAILABLE);
    });
    expect(said(page)).toEqual([]);

    await fireEvent.click(tileOf(1));
    await backToList();

    await waitFor(() => {
      expect(countOf(1)).toBe("9 items");
    });
    expect(s.lists).toHaveLength(3);
  });

  it("an_album_beyond_the_pages_a_read_may_walk_is_unavailable_and_found_on_the_next_return", async () => {
    // Only the first page is loaded, so a read walks two pages; the album landed on the third.
    const s = server({
      albums: 6,
      pageSize: 2,
      landsAt: 5,
      count: 3,
      countAfter: () => 8,
    });
    await openFirstAlbum();
    await removeInViewer(1, 1);

    await backToList();
    await waitFor(() => {
      expect(countOf(1)).toBe(UNAVAILABLE);
    });
    expect(s.lists).toEqual(["", "", "c2"]);

    s.place(0);
    await fireEvent.click(tileOf(1));
    await backToList();
    await waitFor(() => {
      expect(countOf(1)).toBe("8 items");
    });
  });

  it("an_album_on_the_second_page_is_found_within_the_walk_and_nothing_is_inserted_or_moved", async () => {
    const s = server({
      albums: 6,
      pageSize: 2,
      order: [2, 3, 1, 4, 5, 6],
      landsAt: 3,
      count: 3,
      countAfter: () => 8,
    });
    await screen.findByRole("button", { name: "Show more albums" });
    await fireEvent.click(
      screen.getByRole("button", { name: "Show more albums" }),
    );
    await waitFor(() => {
      expect(tileIds()).toHaveLength(4);
    });
    await fireEvent.click(tileOf(1));
    await removeInViewer(1, 1);
    await backToList();

    await waitFor(() => {
      expect(countOf(1)).toBe("8 items");
    });

    // The walk read the first page and then the second, where the album now is.
    expect(s.lists).toEqual(["", "c2", "", "c2"]);
    // Nothing from the walk was inserted: the loaded albums are the four, the cursor is the old one.
    expect(tileIds()).toHaveLength(4);
    expect(tileIds().sort()).toEqual([1, 2, 3, 4].map(albumId).sort());
    await fireEvent.click(
      screen.getByRole("button", { name: "Show more albums" }),
    );
    await waitFor(() => {
      expect(tileIds()).toHaveLength(6);
    });
    expect(s.lists.at(-1)).toBe("c4");
    expect(document.activeElement).toBe(tileOf(1));
  });
});

describe("A return that has nothing to read", () => {
  it("opening_and_leaving_an_album_reads_no_count", async () => {
    const s = server({ count: 5 });
    await openFirstAlbum();
    await backToList();
    await settle();

    expect(s.lists).toHaveLength(1);
    expect(countOf(1)).toBe("5 items");
  });

  it("a_removal_the_server_answered_with_nothing_removed_reads_no_count", async () => {
    const s = server({
      count: 5,
      remove: () =>
        json({ removed: [], skipped: [{ id: asset(2), reason: "not-found" }] }),
    });
    await openFirstAlbum();
    await removeInViewer(2, 2);

    await backToList();
    await settle();

    expect(s.lists).toHaveLength(1);
    expect(countOf(1)).toBe("5 items");
  });
});
