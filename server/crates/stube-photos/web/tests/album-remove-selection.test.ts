import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { polyfillDialog } from "./dialog-polyfill.ts";
import {
  asset,
  detailOf,
  json,
  open,
  pageOf,
  problem,
} from "./albums-helpers.ts";
import {
  A,
  REMOVE,
  day,
  dialog,
  grid,
  held,
  label,
  removeButton,
  server,
  settle,
  viewer,
} from "./album-remove-helpers.ts";
import { pageStatus, recordStatus, viewerStatusText } from "./status.ts";

import {
  heading,
  options,
  picked,
  removeSelected,
  said,
  select,
  tile,
} from "./album-remove-selection-helpers.ts";

beforeAll(polyfillDialog);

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
    expect(
      screen.getByRole("listbox").getAttribute("aria-multiselectable"),
    ).toBe("true");
    expect(
      within(screen.getByRole("toolbar", { name: "Selection" })).getByText(
        "1 selected",
      ),
    ).not.toBeNull();
    await settle();
    expect(said(status)).toEqual(["1 selected", "2 selected", "1 selected"]);
  });

  it("does_not_let_anyone_but_the_owner_remove_others_photos", async () => {
    server([1, 2], [], "member");
    await picked(1);

    expect((removeSelected() as HTMLButtonElement).disabled).toBe(true);
  });
});

describe("Removing the selection", () => {
  it("sends_one_keyed_request_with_the_ids_sorted_and_the_photos_leave", async () => {
    const s = server([1, 2, 3, 4]);
    await picked(3, 1);

    await fireEvent.click(removeSelected());

    await waitFor(() => {
      expect(options()).toHaveLength(2);
    });
    expect(s.sent).toHaveLength(1);
    expect(JSON.parse(s.sent[0]?.raw ?? "{}")).toEqual({
      assets: [asset(1), asset(3)],
    });
    expect(s.sent[0]?.key).toMatch(/^"[0-9a-f-]{36}"$/);
    expect(screen.queryByRole("toolbar", { name: "Selection" })).toBeNull();
    expect(select().getAttribute("aria-pressed")).toBe("false");
    await settle();
    expect(s.app.ctx.calls.toast.map((toast) => toast.message)).toEqual([
      "Removed 2 photos from this album. They're still in your library.",
    ]);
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
      [
        () =>
          json({
            removed: [asset(1)],
            skipped: [{ id: asset(2), reason: "not-found" }],
          }),
      ],
    );
    await picked(1, 2);

    await fireEvent.click(removeSelected());

    await waitFor(() => {
      expect(options()).toHaveLength(1);
    });
    await settle();
    expect(s.app.ctx.calls.toast.map((toast) => toast.message)).toEqual([
      "Removed 1 photo from this album. 1 photo was no longer in it. It's still in your library.",
    ]);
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
    expect(said(status)).toEqual(["Down"]);

    await fireEvent.click(removeSelected());
    await waitFor(() => {
      expect(options()).toHaveLength(1);
    });

    expect(s.sent[1]).toEqual(s.sent[0]);
  });
});

describe("Removing the selection while viewers write", () => {
  it("a_photo_already_pending_is_left_out_of_the_request_and_said_so", async () => {
    const gate = held();
    const s = server(
      [1, 2, 3],
      [
        async () => {
          await gate.promise;
          s.present.splice(s.present.indexOf(2), 1);
          return json({ removed: [asset(2)], skipped: [] });
        },
      ],
    );
    const view = await viewer(2, label(2));
    await fireEvent.click(removeButton(view));
    await fireEvent.click(within(view).getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(dialog()).toBeNull();
    });
    await fireEvent.click(select());
    for (const n of [1, 2, 3]) await fireEvent.click(tile(n));
    const status = recordStatus(pageStatus());

    await fireEvent.click(removeSelected());
    await waitFor(() => {
      expect(s.sent).toHaveLength(2);
    });
    gate.resolve(new Response());
    await waitFor(() => {
      expect(screen.queryAllByRole("option")).toHaveLength(0);
    });
    await settle();

    expect(JSON.parse(s.sent[1]?.raw ?? "{}")).toEqual({
      assets: [asset(1), asset(3)],
    });
    expect(s.app.ctx.calls.toast.map((toast) => toast.message)).toEqual([
      "Removed 2 photos from this album. 1 photo already being removed was left out. They're still in your library.",
    ]);
    expect(said(status)).toEqual([
      "Removed from this album. It's still in your library.",
      "0 selected",
    ]);
  });

  it("a_viewer_remove_on_a_photo_the_request_covers_is_busy_and_sends_nothing", async () => {
    const gate = held();
    const s = server([1, 2, 3], [() => gate.promise]);
    const list = await picked(1, 2);
    await fireEvent.click(removeSelected());
    await fireEvent.keyDown(list, { key: "ArrowLeft" });
    await fireEvent.keyDown(list, { key: "Enter" });
    const view = await screen.findByRole("dialog", { name: label(1) });

    expect(removeButton(view).getAttribute("aria-busy")).toBe("true");
    await fireEvent.click(removeButton(view));
    await settle();
    expect(s.sent).toHaveLength(1);

    gate.resolve(json({ removed: [asset(1), asset(2)], skipped: [] }));
    await screen.findByRole("dialog", { name: label(3) });
    await settle();
    expect(viewerStatusText()).toBe(
      "Removed 2 photos from this album. They're still in your library.",
    );
    expect(s.sent).toHaveLength(1);
  });

  it("a_re_read_asked_for_before_the_removal_cannot_bring_the_photos_back", async () => {
    const stale = held();
    const present = [1, 2, 3];
    const sent: string[] = [];
    const gate = held();
    open(`/albums/${encodeURIComponent(A)}`, {
      detail: () => json(detailOf(1)),
      assets: (_url, count) =>
        count === 2 ? stale.promise : pageOf(present.map(day)),
      other: (url, init) => {
        if (url.pathname === "/api/photos/v1/assets/state")
          return json({ results: [{ id: "x", status: "updated" }] });
        if (url.pathname !== REMOVE) return undefined;
        sent.push(typeof init?.body === "string" ? init.body : "");
        return gate.promise.then(() => {
          present.splice(0, 2);
          return json({ removed: [asset(1), asset(2)], skipped: [] });
        });
      },
    });
    const list = await grid();
    await fireEvent.click(select());
    await fireEvent.click(tile(1));
    await fireEvent.click(tile(2));
    await fireEvent.click(removeSelected());
    await fireEvent.keyDown(list, { key: "ArrowRight" });
    await fireEvent.keyDown(list, { key: "Enter" });
    const view = await screen.findByRole("dialog", { name: label(3) });
    await fireEvent.click(
      within(view).getByRole("button", { name: "Favourite" }),
    );
    await settle();

    gate.resolve(new Response());
    await waitFor(() => {
      expect(screen.getAllByRole("option")).toHaveLength(1);
    });
    stale.resolve(pageOf([1, 2, 3].map(day)));
    await settle();

    expect(screen.getAllByRole("option")).toHaveLength(1);
    expect(sent).toHaveLength(1);
  });
});

describe("Focus after the selection is removed", () => {
  it("goes_to_the_nearest_photo_that_is_not_selected_before_it_when_none_follows", async () => {
    server([1, 2, 3, 4]);
    await picked(3, 4);
    removeSelected().focus();

    await fireEvent.click(removeSelected());

    await waitFor(() => {
      expect(options()).toHaveLength(2);
    });
    await settle();
    expect(document.activeElement).toBe(screen.getByRole("listbox"));
    expect(
      screen.getByRole("listbox").getAttribute("aria-activedescendant"),
    ).toBe(tile(2).id);
  });
});
