import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { album, detailOf, json, open } from "./albums-helpers.ts";
import {
  A,
  UUID_A,
  heading,
  openEdit,
  save,
  type,
} from "./album-edit-helpers.ts";
import {
  ADDED,
  NEWEST,
  OLDEST,
  chooseSort,
  gate,
  polyfillSortScreen,
  settle,
  shown,
  shownAs,
  sortBox,
  sortServer,
} from "./album-sort-helpers.ts";

beforeAll(polyfillSortScreen);

const closed = () =>
  waitFor(() => {
    expect(screen.queryByRole("dialog", { name: "Edit album" })).toBeNull();
  });
const more = () =>
  fireEvent.click(screen.getByRole("button", { name: "Show more photos" }));

describe("Album sort", () => {
  it("the_edit_dialog_offers_the_three_sorts_by_readable_names_and_starts_on_the_albums", async () => {
    const server = sortServer();
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();

    expect(sortBox(dialog).textContent).toContain(NEWEST);
    await fireEvent.click(sortBox(dialog));
    expect(
      within(dialog)
        .getAllByRole("option")
        .map((option) => option.textContent.trim()),
    ).toEqual([NEWEST, OLDEST, ADDED]);
  });

  it("a_sort_alone_sends_only_the_sort_and_the_first_page_comes_in_the_new_order", async () => {
    const server = sortServer();
    open(albumPath(A), server.options);
    await heading("Album 1");
    await shownAs([4, 3, 2, 1]);
    const dialog = await openEdit();
    await chooseSort(dialog, OLDEST);

    await save(dialog);
    await closed();

    expect(server.patches).toHaveLength(1);
    expect(server.patches[0]?.raw).toBe('{"sort":"taken_asc"}');
    expect(server.patches[0]?.ifMatch).toBe('"1"');
    expect(server.patches[0]?.key).toMatch(/^"[0-9a-f-]{36}"$/);
    // The photos are read again, from the first page, and drawn in the new order.
    await shownAs([1, 2, 3, 4]);
    expect(server.reads.map((read) => read.sort)).toEqual([
      "taken_desc",
      "taken_asc",
    ]);
    expect(server.reads.map((read) => read.cursor)).toEqual([null, null]);
  });

  it("choosing_the_sort_the_album_has_sends_nothing_and_reads_nothing", async () => {
    const server = sortServer();
    open(albumPath(A), server.options);
    await heading("Album 1");
    await shownAs([4, 3, 2, 1]);
    const dialog = await openEdit();
    await chooseSort(dialog, OLDEST);
    await chooseSort(dialog, NEWEST);

    await save(dialog);
    await closed();

    expect(server.patches).toHaveLength(0);
    expect(server.reads).toHaveLength(1);
    expect(shown()).toEqual([4, 3, 2, 1]);
  });

  it("a_title_alone_leaves_the_photos_where_they_are", async () => {
    const server = sortServer();
    open(albumPath(A), server.options);
    await heading("Album 1");
    await shownAs([4, 3, 2, 1]);
    const dialog = await openEdit();
    await type(dialog, "Title", "B");

    await save(dialog);
    await closed();

    expect(server.patches[0]?.raw).toBe('{"title":"B"}');
    await settle();
    expect(server.reads).toHaveLength(1);
  });
});

describe("Album sort and the photos already read", () => {
  it("no_request_after_the_change_carries_the_old_cursor", async () => {
    const server = sortServer({ pageSize: 2 });
    open(albumPath(A), server.options);
    await heading("Album 1");
    await shownAs([4, 3]);
    await more();
    await shownAs([4, 3, 2, 1]);
    expect(server.reads.map((read) => read.cursor)).toEqual([
      null,
      "cur:taken_desc:2",
    ]);
    const dialog = await openEdit();
    await chooseSort(dialog, OLDEST);

    await save(dialog);
    await closed();
    await shownAs([1, 2]);
    await more();
    await shownAs([1, 2, 3, 4]);

    expect(server.reads.map((read) => read.cursor)).toEqual([
      null,
      "cur:taken_desc:2",
      null,
      "cur:taken_asc:2",
    ]);
  });

  it("the_old_listing_is_aborted_and_a_late_page_of_it_never_joins_the_new_one", async () => {
    const held = gate();
    const server = sortServer({
      pageSize: 2,
      hold: (read) =>
        read.cursor === "cur:taken_desc:2" ? held.promise : undefined,
    });
    open(albumPath(A), server.options);
    await heading("Album 1");
    await shownAs([4, 3]);
    await more();
    await waitFor(() => {
      expect(server.reads).toHaveLength(2);
    });
    const dialog = await openEdit();
    await chooseSort(dialog, OLDEST);

    await save(dialog);
    await closed();
    await shownAs([1, 2]);
    expect(server.reads[1]?.signal?.aborted).toBe(true);
    held.release();
    await settle();

    expect(shown()).toEqual([1, 2]);
    expect(
      screen.queryByRole("button", { name: "Show more photos" }),
    ).not.toBeNull();
  });

  it("a_late_first_page_of_the_old_sort_never_replaces_the_new_one", async () => {
    const held = gate();
    const server = sortServer({
      hold: (read) => (read.sort === "taken_desc" ? held.promise : undefined),
    });
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await chooseSort(dialog, OLDEST);

    await save(dialog);
    await closed();
    await shownAs([1, 2, 3, 4]);
    held.release();
    await settle();

    expect(shown()).toEqual([1, 2, 3, 4]);
    expect(server.reads[0]?.signal?.aborted).toBe(true);
  });

  it("an_answer_that_comes_after_going_to_another_album_changes_neither_its_header_nor_its_photos", async () => {
    const held = gate();
    const server = sortServer({ holdPatch: () => held.promise });
    const app = open(albumPath(A), {
      ...server.options,
      detail: (url) => (url.pathname.endsWith(UUID_A) ? server.options.detail() : json(detailOf(2))),
    });
    await heading("Album 1");
    const dialog = await openEdit();
    await chooseSort(dialog, OLDEST);
    await save(dialog);
    await waitFor(() => {
      expect(server.patches).toHaveLength(1);
    });

    app.ctx.navigate(albumPath(album(2).id));
    await heading("Album 2");
    held.release();
    await settle();

    expect(screen.getByRole("heading", { level: 1, name: "Album 2" })).not.toBeNull();
    expect(server.reads).toHaveLength(1);
    // The server model answers album 1's photos itself; the one read the app counts is album 2's.
    expect(app.photoRequests()).toHaveLength(1);
  });
});
