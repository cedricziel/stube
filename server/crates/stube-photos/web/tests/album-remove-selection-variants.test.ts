import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { ALBUMS_PATH } from "../src/albums.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { asset, json, problem } from "./albums-helpers.ts";
import {
  dialog,
  grid,
  held,
  label,
  removeButton,
  server,
  settle,
  viewer,
} from "./album-remove-helpers.ts";
import { pageStatus, recordStatus } from "./status.ts";

import {
  options,
  picked,
  removeSelected,
  said,
  select,
  tile,
} from "./album-remove-selection-helpers.ts";

beforeAll(polyfillDialog);

describe("Selecting photos of an album", () => {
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
        options().filter(
          (option) => option.getAttribute("aria-selected") === "true",
        ),
      ).toHaveLength(3);
    });
    await fireEvent.keyDown(list, { key: "ArrowLeft", shiftKey: true });
    await waitFor(() => {
      expect(
        options().filter(
          (option) => option.getAttribute("aria-selected") === "true",
        ),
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
    await fireEvent.keyDown(
      within(view).getByRole("button", { name: "Close" }),
      { key: "Escape" },
    );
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
      options().filter(
        (option) => option.getAttribute("aria-selected") === "true",
      ),
    ).toHaveLength(1);
  });
});

describe("Removing the selection", () => {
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
    expect(
      screen.getByRole("listbox").getAttribute("aria-activedescendant"),
    ).toBe(tile(3).id);
  });

  it("a_refused_removal_ends_its_key", async () => {
    const s = server(
      [1, 2],
      [() => problem("No", 400, "urn:stube:problem:validation")],
    );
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
      within(screen.getByRole("toolbar", { name: "Selection" })).getByText(
        "1 selected",
      ),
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

describe("Focus after the selection is removed", () => {
  it("skips_a_photo_that_is_still_selected_because_its_removal_is_pending_elsewhere", async () => {
    const gate = held();
    const s = server([1, 2, 3, 4], [() => gate.promise]);
    const view = await viewer(3, label(3));
    await fireEvent.click(removeButton(view));
    await fireEvent.click(within(view).getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(dialog()).toBeNull();
    });
    await fireEvent.click(select());
    for (const n of [3, 4, 2]) await fireEvent.click(tile(n));
    removeSelected().focus();

    await fireEvent.click(removeSelected());

    await waitFor(() => {
      expect(options()).toHaveLength(2);
    });
    await settle();
    expect(JSON.parse(s.sent[1]?.raw ?? "{}")).toEqual({
      assets: [asset(2), asset(4)],
    });
    expect(
      screen.getByRole("listbox").getAttribute("aria-activedescendant"),
    ).toBe(tile(1).id);
    gate.resolve(new Response());
  });

  it("does_not_move_when_the_member_went_elsewhere", async () => {
    const gate = held();
    server([1, 2, 3], [() => gate.promise]);
    await picked(1);
    removeSelected().focus();
    await fireEvent.click(removeSelected());
    const other = document.createElement("button");
    other.textContent = "elsewhere";
    document.body.append(other);
    other.focus();

    gate.resolve(json({ removed: [asset(1)], skipped: [] }));
    await waitFor(() => {
      expect(options()).toHaveLength(2);
    });
    await settle();

    expect(document.activeElement).toBe(other);
    other.remove();
  });
});
