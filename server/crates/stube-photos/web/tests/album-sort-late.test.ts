import { beforeAll, describe, expect, it } from "vitest";
import { screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { album, detailOf, json, open, problem } from "./albums-helpers.ts";
import {
  A,
  UUID_A,
  field,
  heading,
  openEdit,
  save,
  type,
} from "./album-edit-helpers.ts";
import {
  ADDED,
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
const noteOf = (dialog: HTMLElement) =>
  within(dialog).getByRole("status").textContent.replace(/\s+/g, " ").trim();

describe("Album sort and a retry", () => {
  it("a_retry_of_a_sort_keeps_its_key_and_bytes", async () => {
    const server = sortServer({
      failPatch: (count) =>
        count === 1 ? new Response(null, { status: 503 }) : undefined,
    });
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await chooseSort(dialog, ADDED);

    await save(dialog);
    await waitFor(() => {
      expect(server.patches).toHaveLength(1);
    });
    await settle();
    await save(dialog);
    await closed();

    expect(server.patches).toHaveLength(2);
    expect(server.patches[1]?.raw).toBe(server.patches[0]?.raw);
    expect(server.patches[1]?.key).toBe(server.patches[0]?.key);
    expect(server.patches[1]?.ifMatch).toBe('"1"');
  });
});

describe("Album sort and the late-write rules", () => {
  it("a_sort_chosen_while_a_title_is_saving_keeps_the_dialog_and_goes_out_alone", async () => {
    const held = gate();
    const server = sortServer({
      holdPatch: (count) => (count === 1 ? held.promise : undefined),
    });
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "B");
    await save(dialog);
    await waitFor(() => {
      expect(server.patches).toHaveLength(1);
    });
    await chooseSort(dialog, OLDEST);

    held.release();
    await waitFor(() => {
      expect(noteOf(dialog)).toBe(
        "Saved. Your newer changes aren't saved yet.",
      );
    });
    // What was saved leaves the photos where they are; the sort is still only chosen.
    expect(shown()).toEqual([4, 3, 2, 1]);
    expect(sortBox(dialog).textContent).toContain(OLDEST);

    await save(dialog);
    await closed();
    expect(server.patches[1]?.raw).toBe('{"sort":"taken_asc"}');
    expect(server.patches[1]?.ifMatch).toBe('"2"');
    expect(server.patches[1]?.key).not.toBe(server.patches[0]?.key);
    await shownAs([1, 2, 3, 4]);
  });

  it("a_sort_changed_again_while_it_is_saving_is_kept_and_sent_alone", async () => {
    const held = gate();
    const server = sortServer({
      holdPatch: (count) => (count === 1 ? held.promise : undefined),
    });
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await chooseSort(dialog, OLDEST);
    await save(dialog);
    await waitFor(() => {
      expect(server.patches).toHaveLength(1);
    });
    await chooseSort(dialog, ADDED);

    held.release();
    await waitFor(() => {
      expect(noteOf(dialog)).toBe(
        "Saved. Your newer changes aren't saved yet.",
      );
    });
    await save(dialog);
    await closed();

    expect(server.patches[1]?.raw).toBe('{"sort":"added_desc"}');
    expect(server.patches[1]?.ifMatch).toBe('"2"');
    expect(server.patches[1]?.key).not.toBe(server.patches[0]?.key);
    await shownAs([3, 1, 4, 2]);
  });

  it("a_refusal_as_stale_takes_the_sort_the_member_did_not_touch", async () => {
    const server = sortServer();
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "B");
    // Someone else sorts the album by when photos were added: revision 2.
    Object.assign(server.state, { sort: "added_desc", revision: 2 });

    await save(dialog);

    await waitFor(() => {
      expect(sortBox(dialog).textContent).toContain(ADDED);
    });
    await save(dialog);
    await closed();
    expect(server.patches[1]?.raw).toBe('{"title":"B"}');
    expect(server.patches[1]?.ifMatch).toBe('"2"');
    // The header read the album again, so the photos follow the sort that is there now.
    await shownAs([3, 1, 4, 2]);
  });

  it("a_refusal_as_stale_keeps_a_sort_the_member_chose_and_says_what_is_there", async () => {
    const server = sortServer();
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await chooseSort(dialog, OLDEST);
    Object.assign(server.state, { sort: "added_desc", revision: 2 });

    await save(dialog);

    await waitFor(() => {
      expect(noteOf(dialog)).toBe(`Sort was changed elsewhere to “${ADDED}”`);
      // The note follows the select in the reading order, and names the field it is about.
      const select = sortBox(dialog).closest(".select");
      expect(select?.nextElementSibling?.getAttribute("role")).toBe("status");
      expect(select?.nextElementSibling?.textContent).toContain(ADDED);
    });
    expect(sortBox(dialog).textContent).toContain(OLDEST);
    await save(dialog);
    await closed();
    expect(server.patches[1]?.raw).toBe('{"sort":"taken_asc"}');
    expect(server.patches[1]?.ifMatch).toBe('"2"');
    expect(server.patches[1]?.key).not.toBe(server.patches[0]?.key);
    await shownAs([1, 2, 3, 4]);
  });

  it("a_refusal_as_stale_that_changed_nothing_in_the_sort_leaves_no_note", async () => {
    const server = sortServer();
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await chooseSort(dialog, OLDEST);
    Object.assign(server.state, { title: "Theirs", revision: 2 });

    await save(dialog);
    await waitFor(() => {
      expect(field(dialog, "Title").value).toBe("Theirs");
    });

    expect(noteOf(dialog)).toBe("");
    expect(sortBox(dialog).textContent).toContain(OLDEST);
  });
});

describe("Album sort and an older answer", () => {
  it("a_late_reread_of_an_older_revision_changes_neither_the_sort_nor_the_photos_on_screen", async () => {
    const reread = gate();
    const reads: (Response | Promise<Response>)[] = [
      json(detailOf(1, { revision: 1, sort: "taken_desc" })),
      reread.promise.then(() =>
        json(detailOf(1, { revision: 2, sort: "taken_asc" })),
      ),
      json(detailOf(1, { revision: 3, sort: "added_desc" })),
    ];
    const B = album(2).id;
    const app = open(albumPath(A), {
      detail: (url) =>
        url.pathname.endsWith(UUID_A)
          ? (reads.shift() ?? problem("Unscripted", 500))
          : json(detailOf(2)),
      other: (url, init) =>
        init?.method === "PATCH" && url.pathname.endsWith(UUID_A)
          ? problem(
              "Precondition failed",
              412,
              "urn:stube:problem:precondition-failed",
            )
          : undefined,
    });
    await heading("Album 1");
    const first = await openEdit();
    await type(first, "Title", "B");
    await save(first);
    await waitFor(() => {
      expect(reads).toHaveLength(1);
    });
    // The member goes to another album and back: the album is read at revision 3.
    app.ctx.navigate(albumPath(B));
    await heading("Album 2");
    app.ctx.navigate(albumPath(A));
    await heading("Album 1");
    await waitFor(() => {
      expect(app.photoRequests()).toHaveLength(3);
    });

    reread.release();
    await settle();

    expect(app.photoRequests()).toHaveLength(3);
    const dialog = await openEdit();
    expect(sortBox(dialog).textContent).toContain(ADDED);
  });
});
