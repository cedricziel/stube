import { beforeAll, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import type { ApiAccess } from "@stube/sdk";
import AlbumPicker from "../src/AlbumPicker.svelte";
import type { AlbumSummary } from "../src/albums.ts";
import type { PickerOutcome } from "../src/AlbumPicker.svelte";
import { album, json, pageOf, problem } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

beforeAll(polyfillDialog);

const made = (n: number, title: string) =>
  json(
    { ...album(n, { title }), sort: "manual", revision: 1, created_at: "2026-07-12T10:00:00Z" },
    { status: 201 },
  );

interface World {
  readonly lists?: (url: URL, count: number) => Response | Promise<Response>;
  readonly create?: (count: number) => Response | Promise<Response>;
}

/** An api over a small server: the album list and `POST /albums`; every request is kept. */
function world({ lists, create }: World = {}) {
  const requests: string[] = [];
  const posts: unknown[] = [];
  let listed = 0;
  const api: ApiAccess = {
    mediaUrl: (path) => path,
    fetch: (target, init) => {
      const url = new URL(target, "http://stube.test");
      requests.push(`${init?.method ?? "GET"} ${url.pathname}${url.search}`);
      if (url.pathname === "/api/photos/v1/albums" && init?.method === "POST") {
        posts.push(JSON.parse(typeof init.body === "string" ? init.body : "null"));
        return Promise.resolve(create?.(posts.length) ?? made(9, "Holiday"));
      }
      if (url.pathname === "/api/photos/v1/albums") {
        listed += 1;
        return Promise.resolve(lists?.(url, listed) ?? pageOf([album(1), album(2)]));
      }
      return Promise.resolve(new Response(null, { status: 404 }));
    },
  };
  return { api, requests, posts };
}

function mountPicker(
  api: ApiAccess,
  onsubmit: (album: AlbumSummary) => Promise<PickerOutcome>,
  extra: { signal?: AbortSignal } = {},
) {
  return render(AlbumPicker, { open: true, api, signal: extra.signal ?? new AbortController().signal, onsubmit });
}

const dialog = () => screen.getByRole("dialog", { name: "Add to album" });
const radios = () => within(dialog()).getAllByRole("radio");
const add = () => within(dialog()).getByRole("button", { name: /^(Add|Retry)$/ });
const ok = (): Promise<PickerOutcome> => Promise.resolve({ ok: true });

describe("AlbumPicker", () => {
  it("picker_lists_own_albums_and_adds_nothing_until_one_is_chosen", async () => {
    const { api, requests } = world();
    const onsubmit = vi.fn(ok);
    mountPicker(api, onsubmit);

    await screen.findByRole("radio", { name: /Album 1/ });

    expect(requests).toEqual(["GET /api/photos/v1/albums?filter=owned"]);
    expect(radios().map((radio) => (radio as HTMLInputElement).checked)).toEqual([false, false]);
    expect((add() as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.click(add());
    expect(onsubmit).not.toHaveBeenCalled();
  });

  it("picker_submits_the_chosen_album_and_closes_on_success", async () => {
    const { api } = world();
    const onsubmit = vi.fn(ok);
    mountPicker(api, onsubmit);
    await fireEvent.click(await screen.findByRole("radio", { name: /Album 2/ }));

    await fireEvent.click(add());

    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Add to album" })).toBeNull();
    });
    expect(onsubmit).toHaveBeenCalledTimes(1);
    expect(onsubmit.mock.calls[0]?.[0].id).toBe(album(2).id);
  });

  it("picker_is_busy_while_submitting_and_refuses_escape_and_cancel", async () => {
    const { api } = world();
    let finish!: (outcome: PickerOutcome) => void;
    const onsubmit = vi.fn(() => new Promise<PickerOutcome>((resolve) => (finish = resolve)));
    mountPicker(api, onsubmit);
    await fireEvent.click(await screen.findByRole("radio", { name: /Album 1/ }));
    await fireEvent.click(add());

    expect(add().getAttribute("aria-busy")).toBe("true");
    expect((within(dialog()).getByRole("button", { name: "Cancel" }) as HTMLButtonElement).disabled).toBe(true);
    const escape = new Event("cancel", { cancelable: true });
    dialog().dispatchEvent(escape);
    expect(escape.defaultPrevented).toBe(true);
    await fireEvent.click(add());
    expect(onsubmit).toHaveBeenCalledTimes(1);

    finish({ ok: true });
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Add to album" })).toBeNull();
    });
  });

  it("picker_keeps_the_album_and_offers_retry_after_a_failure", async () => {
    const { api } = world();
    const onsubmit = vi
      .fn<(album: AlbumSummary) => Promise<PickerOutcome>>()
      .mockResolvedValueOnce({ ok: false, message: "The photos couldn't be added", retry: true })
      .mockResolvedValueOnce({ ok: true });
    mountPicker(api, onsubmit);
    await fireEvent.click(await screen.findByRole("radio", { name: /Album 1/ }));
    await fireEvent.click(add());

    expect(await within(dialog()).findByText("The photos couldn't be added")).not.toBeNull();
    expect(within(dialog()).getByRole("button", { name: "Retry" })).not.toBeNull();
    expect((radios()[0] as HTMLInputElement).checked).toBe(true);
    await fireEvent.click(within(dialog()).getByRole("button", { name: "Retry" }));

    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Add to album" })).toBeNull();
    });
    expect(onsubmit.mock.calls.map((call) => call[0].id)).toEqual([album(1).id, album(1).id]);
  });

  it("picker_reads_the_list_again_when_the_outcome_asks_for_it", async () => {
    const { api, requests } = world();
    const onsubmit = vi.fn(() => Promise.resolve<PickerOutcome>({ ok: false, message: "That album isn't available any more", refresh: true }));
    mountPicker(api, onsubmit);
    await fireEvent.click(await screen.findByRole("radio", { name: /Album 1/ }));

    await fireEvent.click(add());

    expect(await within(dialog()).findByText("That album isn't available any more")).not.toBeNull();
    await waitFor(() => {
      expect(requests.filter((request) => request.startsWith("GET"))).toHaveLength(2);
    });
    expect(radios().some((radio) => (radio as HTMLInputElement).checked)).toBe(false);
  });

  it("picker_shows_more_albums_by_cursor_and_lists_a_repeated_one_once", async () => {
    const { api, requests } = world({
      lists: (url) => (url.searchParams.get("cursor") === "c1" ? pageOf([album(2), album(3)]) : pageOf([album(1), album(2)], "c1")),
    });
    mountPicker(api, vi.fn(ok));
    await screen.findByRole("radio", { name: /Album 1/ });

    await fireEvent.click(within(dialog()).getByRole("button", { name: "Show more albums" }));

    await waitFor(() => {
      expect(radios()).toHaveLength(3);
    });
    expect(requests[1]).toBe("GET /api/photos/v1/albums?filter=owned&cursor=c1");
    expect(within(dialog()).queryByRole("button", { name: "Show more albums" })).toBeNull();
  });

  it("picker_failed_list_offers_try_again", async () => {
    const { api } = world({ lists: (_, count) => (count === 1 ? problem("Albums are down", 500) : pageOf([album(1)])) });
    mountPicker(api, vi.fn(ok));

    expect(await within(dialog()).findByText("Albums are down")).not.toBeNull();
    await fireEvent.click(within(dialog()).getByRole("button", { name: "Try again" }));

    expect(await screen.findByRole("radio", { name: /Album 1/ })).not.toBeNull();
  });

  it("picker_new_album_creates_once_and_adds_to_it_and_a_retry_adds_again_without_creating", async () => {
    const { api, posts } = world();
    const onsubmit = vi
      .fn<(album: AlbumSummary) => Promise<PickerOutcome>>()
      .mockResolvedValueOnce({ ok: false, message: "The photos couldn't be added", retry: true })
      .mockResolvedValueOnce({ ok: true });
    mountPicker(api, onsubmit);
    await screen.findByRole("radio", { name: /Album 1/ });

    await fireEvent.click(within(dialog()).getByRole("button", { name: "New album" }));
    const form = await screen.findByRole("dialog", { name: "New album" });
    await fireEvent.input(within(form).getByRole("textbox", { name: "Title" }), { target: { value: "Holiday" } });
    await fireEvent.click(within(form).getByRole("button", { name: "Create album" }));

    expect(await within(dialog()).findByText("The photos couldn't be added")).not.toBeNull();
    expect(posts).toHaveLength(1);
    expect(radios()[0]?.closest("label")?.textContent).toContain("Holiday");
    expect((radios()[0] as HTMLInputElement).checked).toBe(true);
    await fireEvent.click(within(dialog()).getByRole("button", { name: "Retry" }));

    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Add to album" })).toBeNull();
    });
    expect(posts).toHaveLength(1);
    expect(onsubmit.mock.calls.map((call) => call[0].id)).toEqual([album(9).id, album(9).id]);
  });

  it("picker_ignores_a_list_that_answers_after_it_was_closed_and_reopened", async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    const { api } = world({
      lists: (_, count) => (count === 1 ? gate.then(() => pageOf([album(5)])) : pageOf([album(1)])),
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
    const onsubmit = vi.fn(() => new Promise<PickerOutcome>((resolve) => (finish = resolve)));
    const view = mountPicker(api, onsubmit);
    await fireEvent.click(await screen.findByRole("radio", { name: /Album 1/ }));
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
