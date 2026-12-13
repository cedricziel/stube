import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { album, detailOf, json, open, photo, problem } from "./albums-helpers.ts";

beforeAll(polyfillDialog);

const A = album(1).id;
const found = () => json(detailOf(1));
/** Photo `n`, taken on day `n`, so the viewer's title tells them apart. */
const day = (n: number, extra: Record<string, unknown> = {}) =>
  photo(n, { taken_local: `2026-07-${String(10 + n)} 10:00:00.0`, ...extra });
const label = (n: number) => `photo from 2026-07-${String(10 + n)} 10:00:00.0`;
const page = (items: unknown[], next: string | null = null) => json({ items, next_cursor: next });
const optionAt = (index: number): HTMLElement => {
  const found = screen.getAllByRole("option")[index];
  if (!found) throw new Error(`no photo ${String(index)}`);
  return found;
};
const grid = () => screen.findByRole("listbox", { name: "Photos in this album" });
const dialog = () => screen.queryByRole("dialog");
const archived = () => json({ results: [{ id: "x", status: "updated" }] });
const writes = (url: URL, init?: RequestInit) =>
  url.pathname === "/api/photos/v1/assets/state" && init?.method === "POST" ? archived() : undefined;

describe("The viewer from an album", () => {
  it("enter_opens_the_viewer_on_the_active_photo", async () => {
    open(albumPath(A), { detail: found, assets: () => page([day(1), day(2), day(3)]) });
    const list = await grid();

    await fireEvent.keyDown(list, { key: "ArrowRight" });
    await fireEvent.keyDown(list, { key: "Enter" });

    expect(await screen.findByRole("dialog", { name: label(2) })).not.toBeNull();
  });

  it("clicking_a_photo_opens_the_viewer_on_it", async () => {
    open(albumPath(A), { detail: found, assets: () => page([day(1), day(2), day(3)]) });
    await grid();

    await fireEvent.click(optionAt(2));

    expect(await screen.findByRole("dialog", { name: label(3) })).not.toBeNull();
  });

  it("the_viewer_walks_only_the_loaded_photos", async () => {
    open(albumPath(A), { detail: found, assets: () => page([day(1), day(2)], "c1") });
    const list = await grid();
    await fireEvent.keyDown(list, { key: "Enter" });
    const view = await screen.findByRole("dialog", { name: label(1) });
    expect(within(view).getByText("1 of 2 loaded")).not.toBeNull();

    await fireEvent.click(within(view).getByRole("button", { name: "Next photo" }));
    await fireEvent.click(within(view).getByRole("button", { name: "Next photo" }));

    expect(await screen.findByRole("dialog", { name: label(2) })).not.toBeNull();
    expect(within(view).getByText("2 of 2 loaded")).not.toBeNull();
  });

  it("a_state_write_reads_every_loaded_page_again", async () => {
    const app = open(albumPath(A), {
      detail: found,
      other: writes,
      assets: (url) => (url.searchParams.get("cursor") === "c1" ? page([day(3)]) : page([day(1), day(2)], "c1")),
    });
    await grid();
    await fireEvent.click(screen.getByRole("button", { name: "Show more photos" }));
    await waitFor(() => {
      expect(screen.getAllByRole("option")).toHaveLength(3);
    });
    await fireEvent.click(optionAt(2));
    const view = await screen.findByRole("dialog", { name: label(3) });
    const before = app.photoRequests().length;

    await fireEvent.click(within(view).getByRole("button", { name: "Favourite" }));

    await waitFor(() => {
      expect(app.photoRequests().slice(before)).toEqual([
        `/api/photos/v1/albums/${A.slice(A.lastIndexOf(":") + 1)}/assets`,
        `/api/photos/v1/albums/${A.slice(A.lastIndexOf(":") + 1)}/assets?cursor=c1`,
      ]);
    });
    expect(screen.getAllByRole("option")).toHaveLength(3);
  });

  it("a_photo_that_left_the_album_moves_the_viewer_to_its_neighbour", async () => {
    let reads = 0;
    open(albumPath(A), {
      detail: found,
      other: writes,
      assets: () => {
        reads += 1;
        return reads === 1 ? page([day(1), day(2), day(3)]) : page([day(1), day(3)]);
      },
    });
    const list = await grid();
    await fireEvent.keyDown(list, { key: "ArrowRight" });
    await fireEvent.keyDown(list, { key: "Enter" });
    const view = await screen.findByRole("dialog", { name: label(2) });

    await fireEvent.click(within(view).getByRole("button", { name: "Archive" }));

    expect(await screen.findByRole("dialog", { name: label(3) })).not.toBeNull();
    expect(screen.getAllByRole("option")).toHaveLength(2);
  });

  it("a_failed_read_after_a_write_keeps_the_photos_on_screen", async () => {
    let reads = 0;
    open(albumPath(A), {
      detail: found,
      other: writes,
      assets: () => {
        reads += 1;
        return reads === 1 ? page([day(1), day(2)]) : problem("Photos are down", 500);
      },
    });
    const list = await grid();
    await fireEvent.keyDown(list, { key: "Enter" });
    const view = await screen.findByRole("dialog", { name: label(1) });

    await fireEvent.click(within(view).getByRole("button", { name: "Favourite" }));
    await new Promise((resolve) => setTimeout(resolve, 30));

    expect(screen.getAllByRole("option")).toHaveLength(2);
    expect(screen.queryByText("Photos are down")).toBeNull();
    expect(dialog()).not.toBeNull();
  });

  it("leaving_the_album_closes_the_viewer", async () => {
    const app = open(albumPath(A), { detail: found, assets: () => page([day(1)]) });
    const list = await grid();
    await fireEvent.keyDown(list, { key: "Enter" });
    await screen.findByRole("dialog", { name: label(1) });

    app.ctx.navigate("/albums");

    await screen.findByRole("heading", { level: 1, name: "Albums" });
    expect(dialog()).toBeNull();
  });
});
