import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { detailOf, json, open } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { pageStatus } from "./status.ts";
import {
  A,
  album1,
  field,
  heading,
  openEdit,
  save,
  type,
} from "./album-edit-helpers.ts";
import { albumActions, moreActions } from "./album-action-helpers.ts";

beforeAll(polyfillDialog);

describe("Edit album", () => {
  it("edit_opens_with_the_albums_words_and_saves_with_if_match_and_a_key", async () => {
    const server = album1();
    open(albumPath(A), server.options);
    await heading("Album 1");

    const dialog = await openEdit();

    expect(field(dialog, "Title").value).toBe("Album 1");
    expect(field(dialog, "Description").value).toBe("By the sea");
    await type(dialog, "Title", "  Alps  ");
    await save(dialog);
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Edit album" })).toBeNull();
    });

    expect(server.patches).toHaveLength(1);
    expect(server.patches[0]?.ifMatch).toBe('"1"');
    expect(server.patches[0]?.key).toMatch(/^"[0-9a-f-]{36}"$/);
    // Only what changed goes out, the title trimmed.
    expect(server.patches[0]?.raw).toBe('{"title":"Alps"}');
    expect(await heading("Alps")).not.toBeNull();
    expect(pageStatus().textContent).toBe("Album saved");
    expect(document.activeElement).toBe(moreActions());
  });

  it("saved_album_moves_to_the_top_of_the_list_under_its_new_title", async () => {
    const server = album1();
    open("/albums", server.options);
    await fireEvent.click(
      await screen.findByRole("button", { name: /Album 1/ }),
    );
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "Alps");
    await save(dialog);
    await heading("Alps");

    await fireEvent.click(
      screen.getByRole("button", { name: "Back to Albums" }),
    );

    const tiles = await screen.findAllByRole("listitem");
    expect(tiles[0]?.textContent).toContain("Alps");
    expect(tiles[1]?.textContent).toContain("Album 2");
  });

  it("blank_title_is_refused_before_any_request", async () => {
    const server = album1();
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "   ");

    await save(dialog);

    expect(await within(dialog).findByText("Enter a title")).not.toBeNull();
    expect(server.patches).toHaveLength(0);
    expect(document.activeElement).toBe(field(dialog, "Title"));
  });

  it("saving_what_the_album_already_says_closes_without_a_request", async () => {
    const server = album1();
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", " Album 1 ");

    await save(dialog);

    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Edit album" })).toBeNull();
    });
    expect(server.patches).toHaveLength(0);
  });

  it("enter_in_a_field_saves", async () => {
    const server = album1();
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "Alps");

    const form = dialog.querySelector("form");
    if (!form) throw new Error("no form");
    await fireEvent.submit(form);

    await waitFor(() => {
      expect(server.patches).toHaveLength(1);
    });
  });

  it("an_album_that_is_not_the_members_has_no_edit_button", async () => {
    open(albumPath(A), { detail: () => json(detailOf(1, { role: "viewer" })) });
    await heading("Album 1");

    expect(albumActions()).not.toContain("Edit album");
  });
});
