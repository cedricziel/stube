import { describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { pageStatus } from "./status.ts";
import { album, detailOf, json, open, photo, problem } from "./albums-helpers.ts";

const A = album(1).id;
const B = album(2).id;
const UUID_A = A.slice(A.lastIndexOf(":") + 1);
const found = (url: URL) => json(detailOf(url.pathname.endsWith(UUID_A) ? 1 : 2));
const page = (items: unknown[], next: string | null = null) => json({ items, next_cursor: next });
const grid = () => screen.findByRole("listbox", { name: "Photos in this album" });
const options = () => within(screen.getByRole("listbox", { name: "Photos in this album" })).getAllByRole("option");

describe("Album photos", () => {
  it("photos_are_read_from_the_album_without_asking_for_hidden_ones", async () => {
    const app = open(albumPath(A), { detail: found, assets: () => page([photo(1)]) });

    await grid();

    expect(app.photoRequests()).toEqual([`/api/photos/v1/albums/${UUID_A}/assets`]);
    expect(app.photoRequests().join()).not.toContain("include_hidden");
  });

  it("every_photo_the_server_sent_gets_a_tile_and_none_is_filtered_here", async () => {
    open(albumPath(A), {
      detail: found,
      assets: () =>
        page([photo(1), photo(2, { archived: true }), photo(3, { kind: "video" }), photo(4, { has_motion: true })]),
    });

    await grid();

    expect(options()).toHaveLength(4);
    expect(options()[0]?.id).toBe("asset-00000000-0000-7000-8000-000000000001");
  });

  it("an_album_without_photos_says_so", async () => {
    open(albumPath(A), { detail: found, assets: () => page([]) });

    expect(await screen.findByText("No photos in this album yet")).not.toBeNull();

    expect(screen.queryByRole("listbox", { name: "Photos in this album" })).toBeNull();
  });

  it("a_malformed_page_of_photos_is_a_failed_read_not_a_crash", async () => {
    open(albumPath(A), { detail: found, assets: () => json({}) });

    expect(await screen.findByText("The photos could not be loaded")).not.toBeNull();

    expect(screen.getByRole("button", { name: "Try again" })).not.toBeNull();
    expect(screen.getByRole("heading", { level: 1, name: "Album 1" })).not.toBeNull();
  });

  it("a_failed_read_of_the_photos_offers_try_again", async () => {
    const app = open(albumPath(A), {
      detail: found,
      assets: (_, count) => (count === 1 ? problem("The photos could not be loaded", 500) : page([photo(1)])),
    });

    expect(await screen.findByText("The photos could not be loaded")).not.toBeNull();
    expect(screen.getByRole("heading", { level: 1, name: "Album 1" })).not.toBeNull();

    await fireEvent.click(screen.getByRole("button", { name: "Try again" }));

    expect(await grid()).not.toBeNull();
    expect(app.photoRequests()).toHaveLength(2);
  });

  it("show_more_reads_the_next_page_by_its_cursor_and_ends_with_the_last", async () => {
    const app = open(albumPath(A), {
      detail: found,
      assets: (url) => (url.searchParams.get("cursor") === "c1" ? page([photo(3)]) : page([photo(1), photo(2)], "c1")),
    });
    await grid();
    expect(options()).toHaveLength(2);

    await fireEvent.click(screen.getByRole("button", { name: "Show more photos" }));

    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });
    expect(app.photoRequests()[1]).toBe(`/api/photos/v1/albums/${UUID_A}/assets?cursor=c1`);
    expect(screen.queryByRole("button", { name: "Show more photos" })).toBeNull();
  });

  it("a_failed_show_more_keeps_the_photos_and_names_the_problem", async () => {
    open(albumPath(A), {
      detail: found,
      assets: (url) => (url.searchParams.get("cursor") === "c1" ? problem("Photos are down", 500) : page([photo(1)], "c1")),
    });
    await grid();

    await fireEvent.click(screen.getByRole("button", { name: "Show more photos" }));

    expect(await screen.findByText("Photos are down")).not.toBeNull();
    expect(options()).toHaveLength(1);
    expect(screen.getByRole("button", { name: "Show more photos" })).not.toBeNull();
  });

  it("a_late_page_for_the_album_left_is_ignored", async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    const app = open(albumPath(A), {
      detail: found,
      assets: (url) =>
        url.pathname.includes(UUID_A) ? gate.then(() => page([photo(1), photo(5)])) : page([photo(7)]),
    });
    await waitFor(() => {
      expect(app.photoRequests()).toHaveLength(1);
    });

    app.ctx.navigate(albumPath(B));
    await grid();
    release();
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(options().map((option) => option.id)).toEqual(["asset-00000000-0000-7000-8000-000000000007"]);
  });

  it("a_failed_show_more_after_leaving_the_album_says_nothing", async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    const app = open(albumPath(A), {
      detail: found,
      assets: (url) =>
        url.searchParams.get("cursor") === "c1"
          ? gate.then(() => problem("Photos are down", 500))
          : page([photo(1)], "c1"),
    });
    await grid();
    await fireEvent.click(screen.getByRole("button", { name: "Show more photos" }));
    await waitFor(() => {
      expect(app.photoRequests()).toHaveLength(2);
    });

    app.ctx.navigate("/albums");
    await screen.findByRole("heading", { level: 1, name: "Albums" });
    release();
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(pageStatus().textContent).toBe("");
  });

  it("arrow_keys_move_the_active_photo_and_stop_at_the_ends", async () => {
    open(albumPath(A), { detail: found, assets: () => page([photo(1), photo(2), photo(3)]) });
    const list = await grid();
    const active = () => list.getAttribute("aria-activedescendant");
    expect(active()).toBe(options()[0]?.id);

    await fireEvent.keyDown(list, { key: "ArrowRight" });
    expect(active()).toBe(options()[1]?.id);
    await fireEvent.keyDown(list, { key: "End" });
    expect(active()).toBe(options()[2]?.id);
    await fireEvent.keyDown(list, { key: "ArrowRight" });
    expect(active()).toBe(options()[2]?.id);
    await fireEvent.keyDown(list, { key: "Home" });
    expect(active()).toBe(options()[0]?.id);
    await fireEvent.keyDown(list, { key: "ArrowLeft" });
    expect(active()).toBe(options()[0]?.id);
  });

  it("clicking_a_photo_makes_it_the_active_one", async () => {
    open(albumPath(A), { detail: found, assets: () => page([photo(1), photo(2)]) });
    const list = await grid();

    const second = options()[1];
    if (!second) throw new Error("no second photo");
    await fireEvent.click(second);

    expect(list.getAttribute("aria-activedescendant")).toBe(second.id);
  });
});
