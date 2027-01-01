import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { ALBUMS_PATH, albumPath } from "../src/albums.ts";
import { album, detailOf, json, open, problem } from "./albums-helpers.ts";
import { A, UUID_A, field, heading, openEdit } from "./album-edit-helpers.ts";
import {
  gate,
  polyfillSortScreen,
  settle,
  shown,
  shownAs,
  sortServer,
  staleCursorProblem,
} from "./album-sort-helpers.ts";
import { pageStatus, recordStatus } from "./status.ts";
import { nearEnd } from "./near-end.ts";

beforeAll(polyfillSortScreen);

const ORDER_CHANGED = "This album's order changed. Showing it from the start.";
const FROM_START = "Showing this album from the start.";
const more = nearEnd;
const cursors = (server: { reads: readonly { cursor: string | null }[] }) =>
  server.reads.map((read) => read.cursor);
/** Another device sorts the album by when photos were added. */
const sortedElsewhere = (state: { sort: string; revision: number }) => {
  Object.assign(state, { sort: "added_desc", revision: 2 });
};
/** A cursor refusal on the second read, with the album's sort as it was. */
const staleOnce = {
  failRead: (_: unknown, count: number) =>
    count === 2 ? staleCursorProblem() : undefined,
};

async function onPageOne(server: ReturnType<typeof sortServer>, extra = {}) {
  const app = open(albumPath(A), { ...server.options, ...extra });
  await heading("Album 1");
  await shownAs([4, 3]);
  return app;
}

describe("Album photos after the sort changed on another device", () => {
  it("show_more_with_a_refused_cursor_starts_over_in_the_new_order_and_never_sends_it_again", async () => {
    const server = sortServer({ pageSize: 2 });
    const app = await onPageOne(server);
    sortedElsewhere(server.state);

    more();

    await shownAs([3, 1]);
    // The album was read again, and the new sort drew the first page: no loop, no repeated cursor.
    expect(cursors(server)).toEqual([null, "cur:taken_desc:2", null]);
    expect(app.detailRequests()).toHaveLength(2);
    more();
    await shownAs([3, 1, 4, 2]);
    expect(cursors(server)).toEqual([
      null,
      "cur:taken_desc:2",
      null,
      "cur:added_desc:2",
    ]);
  });

  it("a_refused_cursor_with_the_same_sort_starts_over_from_the_first_page_once", async () => {
    const server = sortServer({ pageSize: 2, ...staleOnce });
    const app = await onPageOne(server);

    more();

    await waitFor(() => {
      expect(cursors(server)).toEqual([null, "cur:taken_desc:2", null]);
    });
    await settle();
    expect(cursors(server)).toHaveLength(3);
    expect(app.detailRequests()).toHaveLength(2);
    await shownAs([4, 3]);
    more();
    await shownAs([4, 3, 2, 1]);
  });

  it("a_header_that_cannot_be_read_does_not_stop_the_first_page_being_read_again", async () => {
    const server = sortServer({ pageSize: 2, ...staleOnce });
    let reads = 0;
    await onPageOne(server, {
      detail: () =>
        ++reads === 1 ? server.options.detail() : problem("Gone wrong", 500),
    });

    more();

    await waitFor(() => {
      expect(cursors(server)).toEqual([null, "cur:taken_desc:2", null]);
    });
    await shownAs([4, 3]);
  });

  it("recovery_happens_once_and_a_first_page_that_fails_shows_its_error_and_retries_the_first_page", async () => {
    const server = sortServer({
      pageSize: 2,
      failRead: (_, count) =>
        count === 2
          ? staleCursorProblem()
          : count === 3
            ? problem("Photos broke", 500)
            : undefined,
    });
    await onPageOne(server);

    more();

    expect(
      await screen.findByRole("button", { name: "Try again" }),
    ).not.toBeNull();
    await settle();
    expect(cursors(server)).toEqual([null, "cur:taken_desc:2", null]);
    await fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await shownAs([4, 3]);
    expect(cursors(server)).toEqual([null, "cur:taken_desc:2", null, null]);
  });

  it.each([
    ["the sort that changed", true],
    ["the same sort", false],
  ])(
    "focus_on_try_again_goes_to_the_title_and_the_change_is_said_once_for_%s",
    async (_name, changed) => {
      const server = sortServer({
        pageSize: 2,
        failRead: (_, count) =>
          count === 2
            ? problem("Photos broke", 500)
            : count === 3 && !changed
              ? staleCursorProblem()
              : undefined,
      });
      await onPageOne(server);
      more();
      const button = await screen.findByRole("button", { name: "Try again" });
      if (changed) sortedElsewhere(server.state);
      button.focus();
      const said = recordStatus(pageStatus());

      await fireEvent.click(button);

      await waitFor(() => {
        expect(cursors(server)).toHaveLength(4);
      });
      await shownAs(changed ? [3, 1] : [4, 3]);
      expect(document.activeElement).toBe(
        screen.getByRole("heading", { level: 1 }),
      );
      // Said once, and said for what happened: another sort, or the same one.
      expect(said.stop().filter(Boolean)).toEqual([
        changed ? ORDER_CHANGED : FROM_START,
      ]);
    },
  );
});

describe("Album photos after a write meets a refused cursor", () => {
  const archive = (url: URL, init?: RequestInit) =>
    url.pathname === "/api/photos/v1/assets/state" && init?.method === "POST"
      ? json({ results: [{ id: "x", status: "updated" }] })
      : undefined;

  /** Opens the first photo and archives it, which reads every page that is shown again. */
  async function archiveFirst(): Promise<void> {
    const list = await screen.findByRole("listbox", {
      name: "Photos in this album",
    });
    await fireEvent.keyDown(list, { key: "Enter" });
    const view = await screen.findByRole("dialog");
    await fireEvent.click(
      within(view).getByRole("button", { name: "Archive" }),
    );
  }

  it("a_new_order_met_while_reading_the_shown_photos_again_starts_over_in_it", async () => {
    const server = sortServer({ pageSize: 2 });
    const wrapped = (url: URL, init?: RequestInit) =>
      archive(url, init) ?? server.options.other(url, init);
    await onPageOne(server, { other: wrapped });
    more();
    await shownAs([4, 3, 2, 1]);
    sortedElsewhere(server.state);
    const said = recordStatus(pageStatus());

    await archiveFirst();

    await waitFor(() => {
      expect(cursors(server)).toEqual([
        null,
        "cur:taken_desc:2",
        null,
        "cur:added_desc:2",
        null,
      ]);
    });
    await shownAs([3, 1]);
    await settle();
    expect(cursors(server)).toHaveLength(5);
    // The viewer went with the old listing, and the title has the focus it left behind.
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(
      screen.getByRole("heading", { level: 1 }),
    );
    expect(said.stop()).toEqual([ORDER_CHANGED]);
  });

  it("with_the_same_sort_an_open_viewer_stays_open_and_keeps_the_focus_while_the_grid_starts_over", async () => {
    const server = sortServer({
      pageSize: 2,
      // The fourth read is the shown pages read again, at the first page's cursor.
      failRead: (_, count) => (count === 4 ? staleCursorProblem() : undefined),
    });
    const wrapped = (url: URL, init?: RequestInit) =>
      archive(url, init) ?? server.options.other(url, init);
    await onPageOne(server, { other: wrapped });
    more();
    await shownAs([4, 3, 2, 1]);
    const said = recordStatus(pageStatus());

    await archiveFirst();

    await waitFor(() => {
      expect(cursors(server)).toEqual([
        null,
        "cur:taken_desc:2",
        null,
        "cur:taken_desc:2",
        null,
      ]);
    });
    await settle();
    // Photo 4 is on the first page again: the viewer has no reason to close.
    const view = screen.getByRole("dialog");
    expect(view.contains(document.activeElement)).toBe(true);
    expect(shown()).toEqual([4, 3]);
    expect(said.stop()).toEqual([FROM_START]);
  });

  it("a_late_page_asked_for_before_the_recovery_never_joins_the_new_listing", async () => {
    const held = gate();
    const server = sortServer({
      pageSize: 1,
      hold: (read) =>
        read.cursor === "cur:taken_desc:2" ? held.promise : undefined,
      // The fifth read is the shown pages read again, at the second page's cursor.
      failRead: (_, count) => (count === 5 ? staleCursorProblem() : undefined),
    });
    const wrapped = (url: URL, init?: RequestInit) =>
      archive(url, init) ?? server.options.other(url, init);
    open(albumPath(A), { ...server.options, other: wrapped });
    await heading("Album 1");
    await shownAs([4]);
    more();
    await shownAs([4, 3]);
    more();
    await waitFor(() => {
      expect(cursors(server)).toEqual([
        null,
        "cur:taken_desc:1",
        "cur:taken_desc:2",
      ]);
    });

    await archiveFirst();
    await waitFor(() => {
      expect(cursors(server)).toHaveLength(6);
    });
    await shownAs([4]);
    held.release();
    await settle();

    // The page the old listing asked for answers into the new one, and is dropped.
    expect(shown()).toEqual([4]);
    expect(cursors(server)).toHaveLength(6);
  });

  it("show_more_asks_for_nothing_while_the_recovery_reads_the_album_again", async () => {
    const reread = gate();
    const server = sortServer({
      pageSize: 1,
      // The fourth read is the shown pages read again, at the first page's cursor.
      failRead: (_, count) => (count === 4 ? staleCursorProblem() : undefined),
    });
    const wrapped = (url: URL, init?: RequestInit) =>
      archive(url, init) ?? server.options.other(url, init);
    let reads = 0;
    open(albumPath(A), {
      ...server.options,
      other: wrapped,
      detail: () =>
        ++reads === 1
          ? server.options.detail()
          : reread.promise.then(() => server.options.detail()),
    });
    await heading("Album 1");
    await shownAs([4]);
    more();
    await shownAs([4, 3]);

    // From the grid: a viewer would have asked for the photos ahead of it.
    await fireEvent.keyDown(
      screen.getByRole("listbox", { name: "Photos in this album" }),
      { key: "f" },
    );
    await waitFor(() => {
      expect(cursors(server)).toHaveLength(4);
    });
    more();
    await settle();
    expect(cursors(server)).toHaveLength(4);
    reread.release();

    await waitFor(() => {
      expect(cursors(server)).toEqual([
        null,
        "cur:taken_desc:1",
        null,
        "cur:taken_desc:1",
        null,
      ]);
    });
    await shownAs([4]);
  });
});

describe("Album photos recovering after the member left the album", () => {
  /** Opens album 1, refuses its cursor, and holds the answer to the album's second reading. */
  async function holdReread(answer: Response) {
    const reread = gate();
    const server = sortServer({ pageSize: 2, ...staleOnce });
    let reads = 0;
    const app = open(albumPath(A), {
      ...server.options,
      detail: (url) =>
        !url.pathname.endsWith(UUID_A)
          ? json(detailOf(2))
          : ++reads === 2
            ? reread.promise.then(() => answer)
            : server.options.detail(),
    });
    await heading("Album 1");
    await shownAs([4, 3]);
    const said = recordStatus(pageStatus());
    more();
    await waitFor(() => {
      expect(reads).toBe(2);
    });
    return { app, server, said, release: reread.release };
  }

  it.each([
    [
      "another sort",
      () => json(detailOf(1, { sort: "added_desc", revision: 2 })),
    ],
    ["the same sort", () => json(detailOf(1))],
  ])(
    "an_answer_for_the_album_left_for_another_album_says_nothing_and_asks_for_nothing_for_%s",
    async (_name, answer) => {
      const { app, server, said, release } = await holdReread(answer());
      app.ctx.navigate(albumPath(album(2).id));
      await heading("Album 2");
      await settle();
      const focused = document.activeElement;
      const reads = server.reads.length;

      release();
      await settle();

      expect(said.stop()).toEqual([]);
      expect(server.reads).toHaveLength(reads);
      expect(screen.getByRole("heading", { level: 1 }).textContent).toBe(
        "Album 2",
      );
      expect(document.activeElement).toBe(focused);
      expect(
        app.detailRequests().filter((path) => path.endsWith(UUID_A)),
      ).toHaveLength(2);
    },
  );

  it.each([
    [
      "another sort",
      () => json(detailOf(1, { sort: "added_desc", revision: 2 })),
    ],
    ["the same sort", () => json(detailOf(1))],
  ])(
    "an_answer_for_the_album_left_for_the_list_says_nothing_and_takes_no_focus_for_%s",
    async (_name, answer) => {
      const { app, server, said, release } = await holdReread(answer());
      app.ctx.navigate(ALBUMS_PATH);
      await waitFor(() => {
        expect(
          screen.queryByRole("button", { name: "Back to Albums" }),
        ).toBeNull();
      });
      await settle();
      const focused = document.activeElement;
      const reads = server.reads.length;

      release();
      await settle();

      expect(said.stop()).toEqual([]);
      expect(server.reads).toHaveLength(reads);
      expect(document.activeElement).toBe(focused);
    },
  );
});

describe("Album photos recovering while the member is somewhere else", () => {
  it("a_reread_that_answers_after_the_member_came_back_to_the_album_takes_no_focus", async () => {
    const reread = gate();
    const server = sortServer({ pageSize: 2, ...staleOnce });
    let reads = 0;
    const app = open(albumPath(A), {
      ...server.options,
      detail: (url) =>
        !url.pathname.endsWith(UUID_A)
          ? json(detailOf(2))
          : ++reads === 2
            ? reread.promise.then(() =>
                json(detailOf(1, { sort: "added_desc", revision: 2 })),
              )
            : server.options.detail(),
    });
    await heading("Album 1");
    await shownAs([4, 3]);
    // The cursor is refused and the album is read again, slowly; the member goes to another album
    // and back, which reads this one afresh, and has focus on nothing.
    more();
    await waitFor(() => {
      expect(reads).toBe(2);
    });
    app.ctx.navigate(albumPath(album(2).id));
    await heading("Album 2");
    app.ctx.navigate(albumPath(A));
    await heading("Album 1");
    (document.activeElement as HTMLElement).blur();
    expect(document.activeElement).toBe(document.body);

    reread.release();
    await settle();

    expect(document.activeElement).toBe(document.body);
  });

  it("a_dialog_that_is_open_keeps_the_focus_when_the_grid_behind_it_is_replaced", async () => {
    const server = sortServer({ pageSize: 2 });
    await onPageOne(server);
    const dialog = await openEdit();
    field(dialog, "Title").focus();
    sortedElsewhere(server.state);

    more();

    await shownAs([3, 1]);
    await settle();
    expect(dialog.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).toBe(field(dialog, "Title"));
  });
});

describe("Album photos after a failure that is not a refused cursor", () => {
  it.each([
    [
      "a 400 for another field",
      () =>
        new Response(
          JSON.stringify({
            type: "urn:stube:problem:validation",
            title: "Bad limit",
            status: 400,
            errors: [{ pointer: "/limit", detail: "too big" }],
          }),
          {
            status: 400,
            headers: { "content-type": "application/problem+json" },
          },
        ),
    ],
    ["a 5xx", () => problem("Photos broke", 500)],
  ])(
    "show_more_keeps_its_cursor_and_its_retry_after_%s",
    async (_name, failure) => {
      const server = sortServer({
        pageSize: 2,
        failRead: (_, count) => (count === 2 ? failure() : undefined),
      });
      const app = await onPageOne(server);

      more();

      await waitFor(() => {
        expect(pageStatus().textContent).toBe("Couldn't load more photos");
      });
      expect(shown()).toEqual([4, 3]);
      await fireEvent.click(screen.getByRole("button", { name: "Try again" }));
      await shownAs([4, 3, 2, 1]);
      expect(cursors(server)).toEqual([
        null,
        "cur:taken_desc:2",
        "cur:taken_desc:2",
      ]);
      expect(app.detailRequests()).toHaveLength(1);
    },
  );
});
