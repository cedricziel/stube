import { beforeAll, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import type { AlbumSummary, PickerOutcome } from "../src/albums.ts";
import { album, pageOf, problem } from "./albums-helpers.ts";
import {
  add,
  dialog,
  made,
  mountPicker,
  ok,
  radios,
  world,
} from "./album-picker-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

beforeAll(polyfillDialog);

type Submit = (chosen: AlbumSummary) => Promise<PickerOutcome>;
const choose = async (name: RegExp) => {
  await fireEvent.click(await screen.findByRole("radio", { name }));
};
const failing = (): Promise<PickerOutcome> =>
  Promise.resolve({
    ok: false,
    message: "The photos couldn't be added",
    retry: true,
  });
const settle = () => new Promise((resolve) => setTimeout(resolve, 20));
const gate = () => {
  let release!: () => void;
  const wait = new Promise<void>((resolve) => (release = resolve));
  return { wait, release };
};

describe("AlbumPicker focus while adding", () => {
  it("enter_on_radio_keeps_focus_in_picker_while_adding", async () => {
    const { api } = world();
    mountPicker(api, () => new Promise<PickerOutcome>(() => undefined));
    await choose(/Album 1/);
    const radio = radios()[0];
    radio?.focus();

    await fireEvent.submit(radio?.closest("form") ?? document.body);

    expect(radio?.closest("fieldset")?.hasAttribute("disabled")).toBe(false);
    expect(radio?.hasAttribute("disabled")).toBe(false);
    expect(radio?.getAttribute("aria-disabled")).toBe("true");
    expect(document.activeElement).toBe(radio);
    expect(dialog().querySelector("form")?.getAttribute("aria-busy")).toBe(
      "true",
    );
  });

  it("a_radio_cannot_be_changed_while_adding", async () => {
    const { api } = world();
    mountPicker(api, () => new Promise<PickerOutcome>(() => undefined));
    await choose(/Album 1/);
    await fireEvent.click(add());

    await fireEvent.click(radios()[1] ?? document.body);

    expect((radios()[0] as HTMLInputElement).checked).toBe(true);
    expect((radios()[1] as HTMLInputElement).checked).toBe(false);
  });

  it("failed_add_keeps_focus_on_retry_and_announces", async () => {
    const { api } = world();
    mountPicker(api, failing);
    await choose(/Album 1/);
    radios()[0]?.focus();

    await fireEvent.click(add());

    const retry = await within(dialog()).findByRole("button", {
      name: "Retry",
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(retry);
    });
    expect(within(dialog()).getByRole("alert").textContent).toContain(
      "couldn't be added",
    );
  });

  it("thrown_submit_is_reported_and_focus_kept", async () => {
    const { api } = world();
    const onsubmit = vi.fn<Submit>().mockRejectedValue(new Error("boom"));
    mountPicker(api, onsubmit);
    await choose(/Album 1/);

    await fireEvent.click(add());

    const retry = await within(dialog()).findByRole("button", {
      name: "Retry",
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(retry);
    });
    expect(within(dialog()).getByRole("alert").textContent).toContain(
      "couldn't be added",
    );
  });

  it("refresh_after_vanished_album_focuses_the_list_not_body", async () => {
    const { api } = world();
    const onsubmit = vi.fn(() =>
      Promise.resolve<PickerOutcome>({
        ok: false,
        message: "That album isn't available any more",
        refresh: true,
      }),
    );
    mountPicker(api, onsubmit);
    await choose(/Album 1/);
    await fireEvent.click(add());

    await waitFor(() => {
      expect(document.activeElement).toBe(radios()[0]);
    });
  });

  it("refresh_that_finds_no_albums_focuses_the_list_group", async () => {
    const { api } = world({
      lists: (_, count) => pageOf(count === 1 ? [album(1)] : []),
    });
    const onsubmit = vi.fn(() =>
      Promise.resolve<PickerOutcome>({
        ok: false,
        message: "Gone",
        refresh: true,
      }),
    );
    mountPicker(api, onsubmit);
    await choose(/Album 1/);
    await fireEvent.click(add());

    await waitFor(() => {
      expect(document.activeElement).toBe(
        within(dialog()).getByRole("group", { name: "Albums" }),
      );
    });
  });

  it("refresh_that_fails_focuses_the_list_group_and_offers_try_again", async () => {
    const { api } = world({
      lists: (_, count) =>
        count === 1 ? pageOf([album(1)]) : problem("Albums are down", 500),
    });
    const onsubmit = vi.fn(() =>
      Promise.resolve<PickerOutcome>({
        ok: false,
        message: "Gone",
        refresh: true,
      }),
    );
    mountPicker(api, onsubmit);
    await choose(/Album 1/);
    await fireEvent.click(add());

    await within(dialog()).findByRole("button", { name: "Try again" });
    await waitFor(() => {
      expect(document.activeElement).toBe(
        within(dialog()).getByRole("group", { name: "Albums" }),
      );
    });
  });

  it("a_refresh_that_answers_after_close_and_reopen_does_not_apply", async () => {
    const slow = gate();
    const { api } = world({
      lists: (_, count) =>
        count === 2
          ? slow.wait.then(() => pageOf([album(7)]))
          : pageOf([album(1)]),
    });
    const onsubmit = vi.fn(() =>
      Promise.resolve<PickerOutcome>({
        ok: false,
        message: "Gone",
        refresh: true,
      }),
    );
    const view = mountPicker(api, onsubmit);
    await choose(/Album 1/);
    await fireEvent.click(add());
    await waitFor(() => {
      expect(within(dialog()).getByRole("alert").textContent).toContain("Gone");
    });
    await view.rerender({ open: false });
    await view.rerender({ open: true });
    await screen.findByRole("radio", { name: /Album 1/ });

    slow.release();
    await settle();

    expect(screen.queryByRole("radio", { name: /Album 7/ })).toBeNull();
    expect(radios()).toHaveLength(1);
  });

  it("paging_dedupes_and_focuses_first_new_album", async () => {
    const { api } = world({
      lists: (url) =>
        url.searchParams.get("cursor") === "c1"
          ? pageOf([album(2), album(3)])
          : pageOf([album(1), album(2)], "c1"),
    });
    mountPicker(api, ok);
    await screen.findByRole("radio", { name: /Album 1/ });
    const more = within(dialog()).getByRole("button", {
      name: "Show more albums",
    });
    more.focus();

    await fireEvent.click(more);

    await waitFor(() => {
      expect(document.activeElement).toBe(radios()[2]);
    });
    expect(radios()).toHaveLength(3);
  });

  it("paging_does_not_steal_focus_from_where_the_member_went", async () => {
    const { api } = world({
      lists: (url) =>
        url.searchParams.get("cursor") === "c1"
          ? pageOf([album(3)])
          : pageOf([album(1), album(2)], "c1"),
    });
    mountPicker(api, ok);
    await screen.findByRole("radio", { name: /Album 1/ });
    const more = within(dialog()).getByRole("button", {
      name: "Show more albums",
    });
    more.focus();
    await fireEvent.click(more);
    radios()[0]?.focus();

    await waitFor(() => {
      expect(radios()).toHaveLength(3);
    });

    expect(document.activeElement).toBe(radios()[0]);
  });

  it("paging_failure_is_announced", async () => {
    const { api } = world({
      lists: (url) =>
        url.searchParams.get("cursor") === "c1"
          ? problem("Down", 500)
          : pageOf([album(1)], "c1"),
    });
    mountPicker(api, ok);
    await screen.findByRole("radio", { name: /Album 1/ });

    await fireEvent.click(
      within(dialog()).getByRole("button", { name: "Show more albums" }),
    );

    const status = await within(dialog()).findByText(
      "More albums could not be loaded.",
    );
    expect(status.closest("[role=status]")).not.toBeNull();
  });

  it("an_empty_list_says_so_and_offers_new_album", async () => {
    const { api } = world({ lists: () => pageOf([]) });
    mountPicker(api, ok);

    expect(await within(dialog()).findByText(/no albums yet/)).not.toBeNull();
    expect(
      within(dialog()).getByRole("button", { name: "New album" }),
    ).not.toBeNull();
    expect((add() as HTMLButtonElement).disabled).toBe(true);
  });
});

describe("AlbumPicker and a create that answers late", () => {
  const create = async (title = "Holiday") => {
    await fireEvent.click(
      within(dialog()).getByRole("button", { name: "New album" }),
    );
    const form = await screen.findByRole("dialog", { name: "New album" });
    await fireEvent.input(
      within(form).getByRole("textbox", { name: "Title" }),
      {
        target: { value: title },
      },
    );
    await fireEvent.click(
      within(form).getByRole("button", { name: "Create album" }),
    );
  };

  it("create_completing_after_picker_closed_does_nothing", async () => {
    const slow = gate();
    const { api } = world({
      create: () => slow.wait.then(() => made(9, "Holiday")),
    });
    const onsubmit = vi.fn<Submit>(ok);
    const view = mountPicker(api, onsubmit);
    await screen.findByRole("radio", { name: /Album 1/ });
    await create();
    await view.rerender({ open: false });

    slow.release();
    await settle();

    expect(onsubmit).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("create_completing_after_close_and_reopen_does_nothing", async () => {
    const slow = gate();
    const { api } = world({
      create: () => slow.wait.then(() => made(9, "Holiday")),
    });
    const onsubmit = vi.fn<Submit>(ok);
    const view = mountPicker(api, onsubmit);
    await screen.findByRole("radio", { name: /Album 1/ });
    await create();
    await view.rerender({ open: false });
    await view.rerender({ open: true });
    await screen.findByRole("radio", { name: /Album 1/ });

    slow.release();
    await settle();

    expect(onsubmit).not.toHaveBeenCalled();
    expect(radios().some((radio) => (radio as HTMLInputElement).checked)).toBe(
      false,
    );
    expect(screen.queryByRole("radio", { name: /Holiday/ })).toBeNull();
  });

  it("a_create_that_fails_after_reopen_shows_nothing_in_the_picker", async () => {
    const slow = gate();
    const { api } = world({
      create: () => slow.wait.then(() => problem("Down", 500)),
    });
    const view = mountPicker(api, ok);
    await screen.findByRole("radio", { name: /Album 1/ });
    await create();
    await view.rerender({ open: false });
    await view.rerender({ open: true });
    await screen.findByRole("radio", { name: /Album 1/ });

    slow.release();
    await settle();

    expect(within(dialog()).getByRole("alert").textContent).toBe("");
  });

  it("create_while_list_loading_adds_to_the_new_album_and_keeps_it_in_the_list", async () => {
    const slow = gate();
    const { api } = world({
      lists: () => slow.wait.then(() => pageOf([album(1)])),
    });
    const onsubmit = vi
      .fn<Submit>()
      .mockResolvedValueOnce({ ok: false, message: "No", retry: true });
    mountPicker(api, onsubmit);
    await create();
    await waitFor(() => {
      expect(onsubmit).toHaveBeenCalledTimes(1);
    });

    slow.release();

    await screen.findByRole("radio", { name: /Holiday/ });
    expect(radios()).toHaveLength(2);
    expect(onsubmit.mock.calls[0]?.[0].id).toBe(album(9).id);
  });

  it("create_while_list_errored_still_adds_and_retries_the_new_album", async () => {
    const { api, posts } = world({
      lists: () => problem("Albums are down", 500),
    });
    const onsubmit = vi
      .fn<Submit>()
      .mockResolvedValueOnce({ ok: false, message: "No", retry: true })
      .mockResolvedValueOnce({ ok: true });
    mountPicker(api, onsubmit);
    await within(dialog()).findByRole("button", { name: "Try again" });
    await create();
    await within(dialog()).findByText("No");

    await fireEvent.click(
      within(dialog()).getByRole("button", { name: "Retry" }),
    );

    await waitFor(() => {
      expect(onsubmit).toHaveBeenCalledTimes(2);
    });
    expect(posts).toHaveLength(1);
    expect(onsubmit.mock.calls.map((call) => call[0].id)).toEqual([
      album(9).id,
      album(9).id,
    ]);
  });
});
