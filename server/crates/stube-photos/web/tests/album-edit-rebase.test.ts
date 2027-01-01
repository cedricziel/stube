import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { open } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import {
  A,
  album1,
  alert,
  field,
  heading,
  openEdit,
  save,
  type,
} from "./album-edit-helpers.ts";

beforeAll(polyfillDialog);

const CHANGED = "This album changed. Review and save again.";
const closed = () =>
  waitFor(() => {
    expect(screen.queryByRole("dialog", { name: "Edit album" })).toBeNull();
  });
/** What a field says about itself: its help text. */
const noteOf = (input: HTMLElement) =>
  (input.getAttribute("aria-describedby") ?? "")
    .split(" ")
    .map((id) => document.getElementById(id)?.textContent ?? "")
    .join(" ")
    .trim();

describe("Edit album after a refusal as stale", () => {
  it("a_field_changed_elsewhere_is_not_put_back_by_the_next_save", async () => {
    const server = album1();
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "B");
    // Another writer changes the description: revision 2.
    server.state.description = "D2";
    server.state.revision = 2;

    await save(dialog);
    expect(await alert(dialog)).toBe(CHANGED);

    await waitFor(() => {
      expect(field(dialog, "Description").value).toBe("D2");
    });
    expect(field(dialog, "Title").value).toBe("B");
    await save(dialog);
    await closed();
    expect(server.patches).toHaveLength(2);
    expect(server.patches[1]?.raw).toBe('{"title":"B"}');
    expect(server.patches[1]?.ifMatch).toBe('"2"');
    expect(server.patches[1]?.key).not.toBe(server.patches[0]?.key);
    expect(server.state).toMatchObject({
      title: "B",
      description: "D2",
      revision: 3,
    });
  });

  it("a_title_changed_elsewhere_is_not_put_back_by_the_next_save", async () => {
    const server = album1();
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Description", "E");
    server.state.title = "A2";
    server.state.revision = 2;

    await save(dialog);
    expect(await alert(dialog)).toBe(CHANGED);

    await waitFor(() => {
      expect(field(dialog, "Title").value).toBe("A2");
    });
    await save(dialog);
    await closed();
    expect(server.patches[1]?.raw).toBe('{"description":"E"}');
    expect(server.patches[1]?.ifMatch).toBe('"2"');
    expect(server.state).toMatchObject({
      title: "A2",
      description: "E",
      revision: 3,
    });
  });

  it("a_field_changed_on_both_sides_keeps_the_members_words_and_says_what_is_there", async () => {
    const server = album1();
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "Mine");
    server.state.title = "Theirs";
    server.state.revision = 2;

    await save(dialog);
    expect(await alert(dialog)).toBe(CHANGED);

    await waitFor(() => {
      expect(noteOf(field(dialog, "Title"))).toBe(
        "Changed elsewhere to “Theirs”",
      );
    });
    expect(field(dialog, "Title").value).toBe("Mine");
    expect(noteOf(field(dialog, "Description"))).toBe("");
    await save(dialog);
    await closed();
    expect(server.patches[1]?.raw).toBe('{"title":"Mine"}');
    expect(server.state.title).toBe("Mine");
  });

  it("the_note_goes_when_the_member_types_in_the_field_again", async () => {
    const server = album1();
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "Mine");
    server.state.title = "Theirs";
    server.state.revision = 2;
    await save(dialog);
    await waitFor(() => {
      expect(noteOf(field(dialog, "Title"))).toBe(
        "Changed elsewhere to “Theirs”",
      );
    });

    await type(dialog, "Title", "Mine too");

    expect(noteOf(field(dialog, "Title"))).toBe("");
  });

  it("two_refusals_in_a_row_each_take_the_album_as_it_is_then", async () => {
    const server = album1();
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "B");
    server.state.description = "D2";
    server.state.revision = 2;
    await save(dialog);
    await waitFor(() => {
      expect(field(dialog, "Description").value).toBe("D2");
    });
    // Before the second save another writer moves on again.
    server.state.description = "D3";
    server.state.revision = 3;

    await save(dialog);
    await waitFor(() => {
      expect(field(dialog, "Description").value).toBe("D3");
    });
    await save(dialog);
    await closed();

    expect(server.patches.map((sent) => sent.ifMatch)).toEqual([
      '"1"',
      '"2"',
      '"3"',
    ]);
    expect(server.patches.map((sent) => sent.raw)).toEqual([
      '{"title":"B"}',
      '{"title":"B"}',
      '{"title":"B"}',
    ]);
    expect(new Set(server.patches.map((sent) => sent.key)).size).toBe(3);
    expect(server.state).toMatchObject({
      title: "B",
      description: "D3",
      revision: 4,
    });
  });

  it("trailing_spaces_alone_do_not_make_the_title_the_members", async () => {
    const server = album1();
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "Album 1   ");
    await type(dialog, "Description", "E");
    server.state.title = "A2";
    server.state.revision = 2;

    await save(dialog);
    expect(await alert(dialog)).toBe(CHANGED);

    expect(server.patches[0]?.raw).toBe('{"description":"E"}');
    await waitFor(() => {
      expect(field(dialog, "Title").value).toBe("A2");
    });
    expect(noteOf(field(dialog, "Title"))).toBe("");
    await save(dialog);
    await closed();
    expect(server.patches[1]?.raw).toBe('{"description":"E"}');
    expect(server.state.title).toBe("A2");
  });

  it("cancelling_after_a_refusal_leaves_the_header_and_the_list_with_what_is_there", async () => {
    const server = album1();
    open("/albums", server.options);
    await fireEvent.click(
      await screen.findByRole("button", { name: /Album 1/ }),
    );
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Description", "E");
    server.state.title = "Renamed elsewhere";
    server.state.revision = 2;
    await save(dialog);
    await waitFor(() => {
      expect(field(dialog, "Title").value).toBe("Renamed elsewhere");
    });

    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Cancel" }),
    );
    await closed();

    expect(await heading("Renamed elsewhere")).not.toBeNull();
    await fireEvent.click(
      screen.getByRole("button", { name: "Back to Albums" }),
    );
    const tiles = await screen.findAllByRole("listitem");
    expect(tiles[0]?.textContent).toContain("Renamed elsewhere");
    expect(tiles[1]?.textContent).toContain("Album 2");
    expect(server.patches).toHaveLength(1);
  });
});
