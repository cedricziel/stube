import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { ALBUMS_PATH } from "../src/albums.ts";
import { albumPhotosEn } from "../src/texts/album-photos-en.ts";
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
import { pageStatus, recordStatus, viewerStatusText } from "./status.ts";

beforeAll(polyfillDialog);

const FAILED = "The photo couldn't be removed from the album";
const said = (status: { stop: () => string[] }): string[] =>
  status.stop().filter((text) => text !== "");
const answered = (...numbers: number[]) =>
  json({ removed: numbers.map(asset), skipped: [] });

describe("A removal that is pending while the viewer changes", () => {
  it("moving_on_to_another_photo_gets_the_one_message_in_the_viewer_and_nothing_moves", async () => {
    const gate = held();
    const s = server([1, 2, 3], [() => gate.promise]);
    const view = await viewer(2, label(2));
    await fireEvent.click(removeButton(view));
    await fireEvent.click(
      within(view).getByRole("button", { name: "Next photo" }),
    );
    await screen.findByRole("dialog", { name: label(3) });
    const next = within(view).getByRole("button", { name: "Next photo" });
    next.focus();
    const page = recordStatus(pageStatus());

    gate.resolve(answered(2));
    await waitFor(() => {
      expect(screen.getAllByRole("option")).toHaveLength(2);
    });
    await settle();

    expect(screen.getByRole("dialog", { name: label(3) })).toBe(view);
    expect(viewerStatusText()).toBe(albumPhotosEn.removed);
    expect(said(page)).toEqual([]);
    expect(document.activeElement).toBe(next);
    expect(s.sent).toHaveLength(1);
  });

  it("closing_and_opening_the_same_photo_again_sends_nothing_and_says_it_once_in_the_viewer", async () => {
    const gate = held();
    const s = server([1, 2, 3], [() => gate.promise]);
    const view = await viewer(2, label(2));
    await fireEvent.click(removeButton(view));
    await fireEvent.click(within(view).getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(dialog()).toBeNull();
    });
    const list = await grid();
    await fireEvent.keyDown(list, { key: "Enter" });
    const again = await screen.findByRole("dialog", { name: label(2) });
    const page = recordStatus(pageStatus());

    expect(removeButton(again).getAttribute("aria-busy")).toBe("true");
    await fireEvent.click(removeButton(again));
    await settle();
    expect(s.sent).toHaveLength(1);
    gate.resolve(answered(2));
    await screen.findByRole("dialog", { name: label(3) });
    await settle();

    expect(s.sent).toHaveLength(1);
    expect(viewerStatusText()).toBe(albumPhotosEn.removed);
    expect(said(page)).toEqual([]);
    expect(screen.queryByText(FAILED)).toBeNull();
  });

  it("an_answer_after_the_viewer_closed_is_said_once_in_the_page_and_focus_stays_put", async () => {
    const gate = held();
    server([1, 2, 3], [() => gate.promise]);
    const view = await viewer(2, label(2));
    await fireEvent.click(removeButton(view));
    await fireEvent.click(within(view).getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(dialog()).toBeNull();
    });
    const other = document.createElement("button");
    other.textContent = "elsewhere";
    document.body.append(other);
    other.focus();
    const page = recordStatus(pageStatus());

    gate.resolve(answered(2));
    await waitFor(() => {
      expect(screen.getAllByRole("option")).toHaveLength(2);
    });
    await settle();

    expect(said(page)).toEqual([albumPhotosEn.removed]);
    expect(document.activeElement).toBe(other);
    other.remove();
  });

  it("leaving_the_album_while_pending_says_nothing_anywhere_and_moves_no_focus", async () => {
    const gate = held();
    const s = server([1, 2, 3], [() => gate.promise]);
    const view = await viewer(2, label(2));
    await fireEvent.click(removeButton(view));
    s.app.ctx.navigate(ALBUMS_PATH);
    await screen.findByRole("heading", { level: 1, name: "Albums" });
    await settle();
    const focused = document.activeElement;
    const page = recordStatus(pageStatus());

    gate.resolve(answered(2));
    await settle();

    expect(said(page)).toEqual([]);
    expect(document.activeElement).toBe(focused);
    expect(dialog()).toBeNull();
  });

  it("a_failure_is_said_once_in_the_viewer_even_after_moving_on_and_the_photo_stays", async () => {
    const gate = held();
    const s = server([1, 2, 3], [() => gate.promise]);
    const view = await viewer(2, label(2));
    await fireEvent.click(removeButton(view));
    await fireEvent.click(
      within(view).getByRole("button", { name: "Next photo" }),
    );
    await screen.findByRole("dialog", { name: label(3) });
    const page = recordStatus(pageStatus());

    gate.resolve(problem("Down", 503));
    await waitFor(() => {
      expect(viewerStatusText()).toBe(FAILED);
    });
    await settle();

    expect(screen.getAllByRole("option")).toHaveLength(3);
    expect(said(page)).toEqual([]);
    expect(s.sent).toHaveLength(1);
  });

  it("each_photo_keeps_its_own_key_for_a_retry_whatever_was_removed_meanwhile", async () => {
    const s = server([1, 2, 3], [() => problem("Down", 503)]);
    const view = await viewer(2, label(2));
    await fireEvent.click(removeButton(view));
    await waitFor(() => {
      expect(viewerStatusText()).toBe(FAILED);
    });
    await fireEvent.click(
      within(view).getByRole("button", { name: "Next photo" }),
    );
    await screen.findByRole("dialog", { name: label(3) });
    await fireEvent.click(removeButton(view));
    await waitFor(() => {
      expect(s.sent).toHaveLength(2);
    });
    await waitFor(() => {
      expect(screen.getAllByRole("option")).toHaveLength(2);
    });
    await screen.findByRole("dialog", { name: label(2) });

    await fireEvent.click(removeButton(view));
    await waitFor(() => {
      expect(s.sent).toHaveLength(3);
    });

    expect(s.sent[2]).toEqual(s.sent[0]);
    expect(s.sent[1]?.key).not.toBe(s.sent[0]?.key);
  });
});

describe("The viewer after a removal", () => {
  it("the_next_photo_takes_over_and_focus_stays_on_the_control_that_was_pressed", async () => {
    server([1, 2, 3]);
    const view = await viewer(2, label(2));
    removeButton(view).focus();

    await fireEvent.click(removeButton(view));

    await screen.findByRole("dialog", { name: label(3) });
    await settle();
    expect(document.activeElement).toBe(removeButton(view));
  });

  it("the_previous_photo_takes_over_when_the_last_one_is_removed", async () => {
    server([1, 2, 3]);
    const view = await viewer(3, label(3));

    await fireEvent.click(removeButton(view));

    await screen.findByRole("dialog", { name: label(2) });
    expect(screen.getAllByRole("option")).toHaveLength(2);
    expect(viewerStatusText()).toBe(albumPhotosEn.removed);
  });

  it("the_only_photo_closes_the_viewer_and_the_title_takes_focus_never_the_body", async () => {
    server([1]);
    const view = await viewer(1, label(1));
    const page = recordStatus(pageStatus());

    await fireEvent.click(removeButton(view));

    await waitFor(() => {
      expect(dialog()).toBeNull();
    });
    await settle();
    expect(document.activeElement).toBe(
      screen.getByRole("heading", { level: 1 }),
    );
    expect(said(page)).toEqual([albumPhotosEn.removed]);
  });

  it("the_control_has_visible_text_of_its_own_next_to_the_icon_close", async () => {
    server([1, 2]);
    const view = await viewer(1, label(1));

    const remove = removeButton(view);
    const close = within(view).getByRole("button", { name: "Close" });

    expect(remove.textContent.trim()).toBe("Remove from album");
    expect(close.textContent.trim()).toBe("");
    expect(
      within(view).getAllByRole("button", { name: /remove/i }),
    ).toHaveLength(1);
  });
});
