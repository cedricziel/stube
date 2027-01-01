import { beforeAll, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { album, asset, json, pageOf, problem } from "./albums-helpers.ts";
import {
  A,
  backToList,
  closeViewer,
  countOf,
  held,
  openFirstAlbum,
  placeholders,
  removeInViewer,
  server,
  settle,
  startRemoval,
  tileIds,
} from "./album-count-helpers.ts";

beforeAll(polyfillDialog);

const UPDATING = "Updating count…";

describe("The last removal out for an album ends the wait, whatever it did", () => {
  const afterA = async (answerB: () => Response) => {
    const b = held();
    const s = server({
      count: 5,
      countAfter: () => 9,
      remove: (n) => (n === 2 ? b.promise : undefined),
    });
    await openFirstAlbum();
    // A removes a photo; B, for another, is still out when the member is back on the list.
    await removeInViewer(2, 2);
    await startRemoval(2, 3);
    await waitFor(() => {
      expect(s.removes).toHaveLength(2);
    });
    await closeViewer();
    await backToList();
    await waitFor(() => {
      expect(s.lists).toHaveLength(2);
    });
    await settle();
    // The return's read found the album and left it, as another removal of it is out.
    expect(countOf(1)).toBe(UPDATING);

    b.resolve(answerB());

    await waitFor(() => {
      expect(countOf(1)).toBe("9 items");
    });
    expect(s.lists).toHaveLength(3);
    await settle();
    expect(placeholders()).toBe(0);
  };

  it("a_removal_that_was_refused_as_not_found_still_ends_it_with_one_read", async () => {
    await afterA(() =>
      problem("Not found", 404, "urn:stube:problem:not-found"),
    );
  });

  it("a_removal_that_removed_nothing_still_ends_it_with_one_read", async () => {
    await afterA(() =>
      json({ removed: [], skipped: [{ id: asset(3), reason: "not-found" }] }),
    );
  });
});

describe("A page that was sent before a removal settled", () => {
  it("the_first_page_with_the_old_count_shows_the_placeholder_and_one_read_the_servers_count", async () => {
    const first = held();
    const second = held();
    const s = server({
      count: 5,
      countAfter: () => 9,
      list: (n) =>
        n === 1 ? first.promise : n === 2 ? second.promise : undefined,
    });
    // The list is being read; the album is opened by its link and photos are removed from it.
    await screen.findByRole("heading", { level: 1, name: "Albums" });
    s.app.ctx.navigate(albumPath(A));
    await removeInViewer(2, 2);
    await backToList();

    first.resolve(pageOf([album(1, { count: 5 })]));
    await waitFor(() => {
      expect(s.lists).toHaveLength(2);
    });
    await waitFor(() => {
      expect(countOf(1)).toBe(UPDATING);
    });
    second.resolve(pageOf([album(1, { count: 9 })]));

    await waitFor(() => {
      expect(countOf(1)).toBe("9 items");
    });
    expect(s.lists).toHaveLength(2);
  });

  it("a_page_of_show_more_with_the_old_count_is_read_again_and_the_cursor_is_kept", async () => {
    const more = held();
    const refresh = held();
    const s = server({
      albums: 5,
      pageSize: 2,
      order: [2, 3, 4, 1, 5],
      count: 5,
      countAfter: () => 9,
      list: (n) =>
        n === 2 ? more.promise : n === 3 ? refresh.promise : undefined,
    });
    await screen.findByRole("button", { name: "Show more albums" });
    screen.getByRole("button", { name: "Show more albums" }).click();
    await waitFor(() => {
      expect(s.lists).toHaveLength(2);
    });
    // Album 1 is on the page that is still out, so the list does not hold it.
    s.app.ctx.navigate(albumPath(A));
    await removeInViewer(2, 2);
    await backToList();

    more.resolve(
      pageOf([album(4, { count: 104 }), album(1, { count: 5 })], "c4"),
    );
    await waitFor(() => {
      expect(s.lists).toHaveLength(3);
    });
    expect(countOf(1)).toBe(UPDATING);
    refresh.resolve(pageOf([album(1, { count: 9 }), album(2), album(3)], "c2"));

    await waitFor(() => {
      expect(countOf(1)).toBe("9 items");
    });
    expect(tileIds()).toHaveLength(4);
    expect(
      screen.getByRole("button", { name: "Show more albums" }),
    ).not.toBeNull();
  });

  it("a_page_sent_after_the_settlement_is_trusted_and_nothing_is_read_again", async () => {
    const s = server({ path: albumPath(A), count: 5, countAfter: () => 9 });
    await removeInViewer(2, 2);

    await backToList();

    await waitFor(() => {
      expect(countOf(1)).toBe("9 items");
    });
    await settle();
    expect(s.lists).toHaveLength(1);
    expect(placeholders()).toBe(0);
  });
});
