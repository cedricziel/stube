import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { ALBUMS_PATH } from "../src/albums.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { asset, json, problem } from "./albums-helpers.ts";
import { dialog, grid, held, label, server, settle } from "./album-remove-helpers.ts";
import { pageStatus, recordStatus } from "./status.ts";

beforeAll(polyfillDialog);

const options = () => screen.getAllByRole("option");
const tile = (n: number): HTMLElement => {
  const found = options().find((option) => option.getAttribute("aria-label") === label(n));
  if (!found) throw new Error(`no photo ${String(n)}`);
  return found;
};
const select = () => screen.getByRole("button", { name: "Select" });
const removeSelected = () =>
  within(screen.getByRole("toolbar", { name: "Selection" })).getByRole("button", {
    name: "Remove from album",
  });
const heading = () => screen.getByRole("heading", { level: 1 });
const said = (status: { stop: () => string[] }): string[] =>
  status.stop().filter((text) => text !== "");

/** Selection mode on, with the photos `numbers` picked by clicking them. */
async function picked(...numbers: number[]): Promise<HTMLElement> {
  const list = await grid();
  await fireEvent.click(select());
  for (const n of numbers) await fireEvent.click(tile(n));
  return list;
}

describe("Selecting photos of an album", () => {
  it("select_mode_toggles_photos_into_the_selection_instead_of_opening_the_viewer", async () => {
    server([1, 2, 3]);
    await grid();
    expect(select().getAttribute("aria-pressed")).toBe("false");
    const status = recordStatus(pageStatus());

    await fireEvent.click(select());
    await fireEvent.click(tile(2));
    await fireEvent.click(tile(3));
    await fireEvent.click(tile(2));

    expect(select().getAttribute("aria-pressed")).toBe("true");
    expect(dialog()).toBeNull();
    expect(tile(3).getAttribute("aria-selected")).toBe("true");
    expect(tile(2).getAttribute("aria-selected")).toBe("false");
    expect(screen.getByRole("listbox").getAttribute("aria-multiselectable")).toBe("true");
    expect(
      within(screen.getByRole("toolbar", { name: "Selection" })).getByText("1 selected"),
    ).not.toBeNull();
    await settle();
    expect(said(status)).toEqual(["1 selected", "2 selected", "1 selected"]);
  });

  it("is_not_offered_to_anyone_but_the_owner", async () => {
    server([1, 2], [], "member");
    await grid();

    expect(screen.queryByRole("button", { name: "Select" })).toBeNull();
  });

  it("the_keyboard_selects_with_space_extends_with_shift_and_leaves_with_escape", async () => {
    server([1, 2, 3, 4]);
    const list = await grid();
    await fireEvent.click(select());
    list.focus();
    const status = recordStatus(pageStatus());

    await fireEvent.keyDown(list, { key: " " });
    await fireEvent.keyDown(list, { key: "ArrowRight", shiftKey: true });
    await fireEvent.keyDown(list, { key: "ArrowRight", shiftKey: true });

    await waitFor(() => {
      expect(
        options().filter((option) => option.getAttribute("aria-selected") === "true"),
      ).toHaveLength(3);
    });
    await fireEvent.keyDown(list, { key: "ArrowLeft", shiftKey: true });
    await waitFor(() => {
      expect(
        options().filter((option) => option.getAttribute("aria-selected") === "true"),
      ).toHaveLength(2);
    });
    await fireEvent.keyDown(list, { key: "Escape" });

    expect(select().getAttribute("aria-pressed")).toBe("false");
    expect(screen.queryByRole("toolbar", { name: "Selection" })).toBeNull();
    await settle();
    expect(said(status)).toEqual([
      "1 selected",
      "2 selected",
      "3 selected",
      "2 selected",
      "0 selected",
    ]);
  });

  it("enter_still_opens_the_viewer_in_select_mode_and_escape_in_the_viewer_is_the_viewers", async () => {
    server([1, 2]);
    const list = await grid();
    await fireEvent.click(select());
    list.focus();

    await fireEvent.keyDown(list, { key: "Enter" });

    const view = await screen.findByRole("dialog", { name: label(1) });
    await fireEvent.keyDown(within(view).getByRole("button", { name: "Close" }), { key: "Escape" });
    expect(select().getAttribute("aria-pressed")).toBe("true");
  });

  it("selects_at_most_five_hundred_photos_and_says_so", async () => {
    server(Array.from({ length: 501 }, (_, index) => index + 1));
    const list = await grid();
    await fireEvent.click(select());
    list.focus();
    await fireEvent.keyDown(list, { key: " " });
    const status = recordStatus(pageStatus());

    await fireEvent.keyDown(list, { key: "End", shiftKey: true });
    await settle();

    expect(said(status)).toEqual(["You can select up to 500 photos"]);
    expect(
      options().filter((option) => option.getAttribute("aria-selected") === "true"),
    ).toHaveLength(1);
  });
});

describe("Removing the selection", () => {
  it("sends_one_keyed_request_with_the_ids_sorted_and_the_photos_leave", async () => {
    const s = server([1, 2, 3, 4]);
    await picked(3, 1);
    const status = recordStatus(pageStatus());

    await fireEvent.click(removeSelected());

    await waitFor(() => {
      expect(options()).toHaveLength(2);
    });
    expect(s.sent).toHaveLength(1);
    expect(JSON.parse(s.sent[0]?.raw ?? "{}")).toEqual({ assets: [asset(1), asset(3)] });
    expect(s.sent[0]?.key).toMatch(/^"[0-9a-f-]{36}"$/);
    expect(screen.queryByRole("toolbar", { name: "Selection" })).toBeNull();
    expect(select().getAttribute("aria-pressed")).toBe("false");
    await settle();
    expect(said(status)).toContain(
      "Removed 2 photos from this album. They're still in your library",
    );
  });

  it("puts_focus_on_the_grid_at_the_nearest_photo_that_stays", async () => {
    server([1, 2, 3, 4]);
    await picked(2);
    removeSelected().focus();

    await fireEvent.click(removeSelected());

    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });
    await settle();
    expect(document.activeElement).toBe(screen.getByRole("listbox"));
    expect(screen.getByRole("listbox").getAttribute("aria-activedescendant")).toBe(tile(3).id);
  });

  it("removing_every_photo_shows_the_empty_state_and_puts_focus_on_the_title", async () => {
    server([1, 2]);
    await picked(1, 2);
    removeSelected().focus();

    await fireEvent.click(removeSelected());

    await screen.findByText("No photos in this album yet");
    await settle();
    expect(document.activeElement).toBe(heading());
    expect(screen.queryByRole("button", { name: "Select" })).toBeNull();
  });

  it("a_mixed_answer_is_told_from_the_servers_own_lists", async () => {
    const s = server(
      [1, 2, 3],
      [() => json({ removed: [asset(1)], skipped: [{ id: asset(2), reason: "not-found" }] })],
    );
    await picked(1, 2);
    const status = recordStatus(pageStatus());

    await fireEvent.click(removeSelected());

    await waitFor(() => {
      expect(options()).toHaveLength(1);
    });
    await settle();
    expect(said(status)).toContain(
      "Removed 1 photo from this album. It's still in your library; 1 photo was not in this album any more",
    );
    expect(s.sent).toHaveLength(1);
  });

  it("a_failed_removal_keeps_the_selection_and_a_retry_sends_the_same_key_and_bytes", async () => {
    const s = server([1, 2, 3], [() => problem("Down", 503)]);
    await picked(1, 2);
    const status = recordStatus(pageStatus());

    await fireEvent.click(removeSelected());
    await waitFor(() => {
      expect(s.sent).toHaveLength(1);
    });
    await settle();
    expect(options()).toHaveLength(3);
    expect(tile(1).getAttribute("aria-selected")).toBe("true");
    expect(said(status)).toContain("The photo couldn't be removed from the album");

    await fireEvent.click(removeSelected());
    await waitFor(() => {
      expect(options()).toHaveLength(1);
    });

    expect(s.sent[1]).toEqual(s.sent[0]);
  });

  it("a_refused_removal_ends_its_key", async () => {
    const s = server([1, 2], [() => problem("No", 400, "urn:stube:problem:validation")]);
    await picked(1);

    await fireEvent.click(removeSelected());
    await waitFor(() => {
      expect(s.sent).toHaveLength(1);
    });
    await settle();
    await fireEvent.click(removeSelected());
    await waitFor(() => {
      expect(s.sent).toHaveLength(2);
    });

    expect(s.sent[1]?.raw).toBe(s.sent[0]?.raw);
    expect(s.sent[1]?.key).not.toBe(s.sent[0]?.key);
  });

  it("one_request_at_a_time_and_a_choice_made_meanwhile_stays_selected", async () => {
    const gate = held();
    const s = server([1, 2, 3], [() => gate.promise]);
    await picked(1);

    await fireEvent.click(removeSelected());
    await fireEvent.click(removeSelected());
    await fireEvent.click(tile(3));
    await settle();
    expect(s.sent).toHaveLength(1);
    gate.resolve(json({ removed: [asset(1)], skipped: [] }));

    await waitFor(() => {
      expect(options()).toHaveLength(2);
    });
    await settle();
    expect(tile(3).getAttribute("aria-selected")).toBe("true");
    expect(select().getAttribute("aria-pressed")).toBe("true");
    expect(
      within(screen.getByRole("toolbar", { name: "Selection" })).getByText("1 selected"),
    ).not.toBeNull();
  });

  it("an_answer_after_the_member_left_the_album_changes_nothing", async () => {
    const gate = held();
    const s = server([1, 2], [() => gate.promise]);
    await picked(1);
    await fireEvent.click(removeSelected());
    s.app.ctx.navigate(ALBUMS_PATH);
    await screen.findByRole("heading", { level: 1, name: "Albums" });
    await settle();
    const focused = document.activeElement;
    const status = recordStatus(pageStatus());
    const reads = s.details();

    gate.resolve(json({ removed: [asset(1)], skipped: [] }));
    await settle();

    expect(document.activeElement).toBe(focused);
    expect(said(status)).toEqual([]);
    expect(s.details()).toBe(reads);
  });

  it("reads_the_album_and_the_listing_again_after_the_removal", async () => {
    const s = server([1, 2, 3]);
    await picked(1);
    const before = s.app.photoRequests().length;
    const reads = s.details();

    await fireEvent.click(removeSelected());

    await waitFor(() => {
      expect(s.details()).toBe(reads + 1);
      expect(s.app.photoRequests().length).toBe(before + 1);
    });
  });
});
