import { beforeAll, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import type { AlbumSummary, PickerOutcome } from "../src/albums.ts";
import { album, pageOf, problem } from "./albums-helpers.ts";
import {
  add,
  dialog,
  mountPicker,
  ok,
  radios,
  world,
} from "./album-picker-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

beforeAll(polyfillDialog);

describe("AlbumPicker, further albums, failures and a new album", () => {
  it("picker_shows_more_albums_by_cursor_and_lists_a_repeated_one_once", async () => {
    const { api, requests } = world({
      lists: (url) =>
        url.searchParams.get("cursor") === "c1"
          ? pageOf([album(2), album(3)])
          : pageOf([album(1), album(2)], "c1"),
    });
    mountPicker(api, vi.fn(ok));
    await screen.findByRole("radio", { name: /Album 1/ });

    await fireEvent.click(
      within(dialog()).getByRole("button", { name: "Show more albums" }),
    );

    await waitFor(() => {
      expect(radios()).toHaveLength(3);
    });
    expect(requests[1]).toBe(
      "GET /api/photos/v1/albums?filter=owned&cursor=c1",
    );
    expect(
      within(dialog()).queryByRole("button", { name: "Show more albums" }),
    ).toBeNull();
  });

  it("picker_failed_list_offers_try_again", async () => {
    const { api } = world({
      lists: (_, count) =>
        count === 1 ? problem("Albums are down", 500) : pageOf([album(1)]),
    });
    mountPicker(api, vi.fn(ok));

    expect(await within(dialog()).findByText("Albums are down")).not.toBeNull();
    await fireEvent.click(
      within(dialog()).getByRole("button", { name: "Try again" }),
    );

    expect(
      await screen.findByRole("radio", { name: /Album 1/ }),
    ).not.toBeNull();
  });

  it("picker_new_album_creates_once_and_adds_to_it_and_a_retry_adds_again_without_creating", async () => {
    const { api, posts } = world();
    const onsubmit = vi
      .fn<(album: AlbumSummary) => Promise<PickerOutcome>>()
      .mockResolvedValueOnce({
        ok: false,
        message: "The photos couldn't be added",
        retry: true,
      })
      .mockResolvedValueOnce({ ok: true });
    mountPicker(api, onsubmit);
    await screen.findByRole("radio", { name: /Album 1/ });

    await fireEvent.click(
      within(dialog()).getByRole("button", { name: "New album" }),
    );
    const form = await screen.findByRole("dialog", { name: "New album" });
    await fireEvent.input(
      within(form).getByRole("textbox", { name: "Title" }),
      {
        target: { value: "Holiday" },
      },
    );
    await fireEvent.click(
      within(form).getByRole("button", { name: "Create album" }),
    );

    expect(
      await within(dialog()).findByText("The photos couldn't be added"),
    ).not.toBeNull();
    expect(posts).toHaveLength(1);
    expect(radios()[0]?.closest("label")?.textContent).toContain("Holiday");
    expect((radios()[0] as HTMLInputElement).checked).toBe(true);
    await fireEvent.click(
      within(dialog()).getByRole("button", { name: "Retry" }),
    );

    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Add to album" })).toBeNull();
    });
    expect(posts).toHaveLength(1);
    expect(onsubmit.mock.calls.map((call) => call[0].id)).toEqual([
      album(9).id,
      album(9).id,
    ]);
  });

  it("picker_ignores_a_list_that_answers_after_it_was_closed_and_reopened", async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    const { api } = world({
      lists: (_, count) =>
        count === 1 ? gate.then(() => pageOf([album(5)])) : pageOf([album(1)]),
    });
    const view = mountPicker(api, vi.fn(ok));
    await view.rerender({ open: false });
    await view.rerender({ open: true });
    await screen.findByRole("radio", { name: /Album 1/ });

    release();
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(radios()).toHaveLength(1);
    expect(screen.queryByRole("radio", { name: /Album 5/ })).toBeNull();
  });

  it("picker_says_nothing_of_a_submit_that_answers_after_it_was_closed", async () => {
    const { api } = world();
    let finish!: (outcome: PickerOutcome) => void;
    const onsubmit = vi.fn(
      () => new Promise<PickerOutcome>((resolve) => (finish = resolve)),
    );
    const view = mountPicker(api, onsubmit);
    await fireEvent.click(
      await screen.findByRole("radio", { name: /Album 1/ }),
    );
    await fireEvent.click(add());
    await view.rerender({ open: false });
    await view.rerender({ open: true });
    await screen.findByRole("radio", { name: /Album 1/ });

    finish({ ok: false, message: "The photos couldn't be added", retry: true });
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(screen.queryByText("The photos couldn't be added")).toBeNull();
    expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
  });
});
