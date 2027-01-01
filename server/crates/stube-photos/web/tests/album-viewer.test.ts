import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import {
  album,
  detailOf,
  json,
  open,
  photo,
  photoLabel,
  problem,
} from "./albums-helpers.ts";
import { nearEnd } from "./near-end.ts";

beforeAll(polyfillDialog);

const A = album(1).id;
const found = () => json(detailOf(1));
/** Photo `n`, taken on day `n`, so the viewer's title tells them apart. */
const day = (n: number, extra: Record<string, unknown> = {}) =>
  photo(n, { taken_local: `2026-07-${String(10 + n)} 10:00:00.0`, ...extra });
const label = (n: number) => photoLabel(`2026-07-${String(10 + n)} 10:00:00.0`);
const page = (items: unknown[], next: string | null = null) =>
  json({ items, next_cursor: next });
const optionAt = (index: number): HTMLElement => {
  const found = screen.getAllByRole("option")[index];
  if (!found) throw new Error(`no photo ${String(index)}`);
  return found;
};
const grid = () =>
  screen.findByRole("listbox", { name: "Photos in this album" });
const dialog = () => screen.queryByRole("dialog");
const archived = () => json({ results: [{ id: "x", status: "updated" }] });
const writes = (url: URL, init?: RequestInit) =>
  url.pathname === "/api/photos/v1/assets/state" && init?.method === "POST"
    ? archived()
    : undefined;

describe("The viewer from an album", () => {
  it("enter_opens_the_viewer_on_the_active_photo", async () => {
    open(albumPath(A), {
      detail: found,
      assets: () => page([day(1), day(2), day(3)]),
    });
    const list = await grid();

    await fireEvent.keyDown(list, { key: "ArrowRight" });
    await fireEvent.keyDown(list, { key: "Enter" });

    expect(
      await screen.findByRole("dialog", { name: label(2) }),
    ).not.toBeNull();
  });

  it("clicking_a_photo_opens_the_viewer_on_it", async () => {
    open(albumPath(A), {
      detail: found,
      assets: () => page([day(1), day(2), day(3)]),
    });
    await grid();

    await fireEvent.click(optionAt(2));

    expect(
      await screen.findByRole("dialog", { name: label(3) }),
    ).not.toBeNull();
  });

  it("the_viewer_walks_only_the_loaded_photos", async () => {
    open(albumPath(A), {
      detail: found,
      assets: () => page([day(1), day(2)], "c1"),
    });
    const list = await grid();
    await fireEvent.keyDown(list, { key: "Enter" });
    const view = await screen.findByRole("dialog", { name: label(1) });
    expect(within(view).getByText("1 of 2 loaded")).not.toBeNull();

    await fireEvent.click(
      within(view).getByRole("button", { name: "Next photo" }),
    );
    await fireEvent.click(
      within(view).getByRole("button", { name: "Next photo" }),
    );

    expect(
      await screen.findByRole("dialog", { name: label(2) }),
    ).not.toBeNull();
    expect(within(view).getByText("2 of 2 loaded")).not.toBeNull();
  });

  it("a_state_write_reads_every_loaded_page_again", async () => {
    const app = open(albumPath(A), {
      detail: found,
      other: writes,
      assets: (url) =>
        url.searchParams.get("cursor") === "c1"
          ? page([day(3)])
          : page([day(1), day(2)], "c1"),
    });
    await grid();
    nearEnd();
    await waitFor(() => {
      expect(screen.getAllByRole("option")).toHaveLength(3);
    });
    await fireEvent.click(optionAt(2));
    const view = await screen.findByRole("dialog", { name: label(3) });
    const before = app.photoRequests().length;

    await fireEvent.click(
      within(view).getByRole("button", { name: "Favourite" }),
    );

    await waitFor(() => {
      expect(app.photoRequests().slice(before)).toEqual([
        `/api/photos/v1/albums/${A.slice(A.lastIndexOf(":") + 1)}/assets`,
        `/api/photos/v1/albums/${A.slice(A.lastIndexOf(":") + 1)}/assets?cursor=c1&limit=200`,
      ]);
    });
    expect(screen.getAllByRole("option")).toHaveLength(3);
  });

  it("archiving_in_album_keeps_the_photo_on_screen", async () => {
    let archivedNow = false;
    open(albumPath(A), {
      detail: found,
      other: (url, init) => {
        if (
          url.pathname !== "/api/photos/v1/assets/state" ||
          init?.method !== "POST"
        )
          return undefined;
        archivedNow = true;
        return archived();
      },
      assets: () => page([day(1), day(2, { archived: archivedNow }), day(3)]),
    });
    const list = await grid();
    await fireEvent.keyDown(list, { key: "ArrowRight" });
    await fireEvent.keyDown(list, { key: "Enter" });
    const view = await screen.findByRole("dialog", { name: label(2) });

    await fireEvent.click(
      within(view).getByRole("button", { name: "Archive" }),
    );

    await waitFor(() => {
      expect(
        within(view).getByRole("button", { name: "Unarchive" }),
      ).not.toBeNull();
    });
    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(screen.getByRole("dialog", { name: label(2) })).toBe(view);
    expect(screen.getAllByRole("option")).toHaveLength(3);
  });

  it("photo_gone_during_write_closes_viewer_and_focuses_title_even_with_neighbour", async () => {
    let reads = 0;
    open(albumPath(A), {
      detail: found,
      other: writes,
      assets: () => {
        reads += 1;
        return reads === 1
          ? page([day(1), day(2), day(3)])
          : page([day(1), day(3)]);
      },
    });
    const list = await grid();
    await fireEvent.keyDown(list, { key: "ArrowRight" });
    await fireEvent.keyDown(list, { key: "Enter" });
    const view = await screen.findByRole("dialog", { name: label(2) });

    await fireEvent.click(
      within(view).getByRole("button", { name: "Archive" }),
    );

    await waitFor(() => {
      expect(dialog()).toBeNull();
    });
    expect(screen.getAllByRole("option")).toHaveLength(2);
    expect(document.activeElement).toBe(
      screen.getByRole("heading", { level: 1 }),
    );
  });

  it("overlapping_revalidations_keep_the_latest_write", async () => {
    const server = { favourite: false, archived: false };
    const gates: {
      snapshot: unknown[];
      release: () => void;
      done: Promise<void>;
    }[] = [];
    open(albumPath(A), {
      detail: found,
      other: (url, init) => {
        if (
          url.pathname !== "/api/photos/v1/assets/state" ||
          init?.method !== "POST"
        )
          return undefined;
        const sent = JSON.parse(
          typeof init.body === "string" ? init.body : "{}",
        ) as {
          favourite?: boolean;
          archived?: boolean;
        };
        if (sent.favourite !== undefined) server.favourite = sent.favourite;
        if (sent.archived !== undefined) server.archived = sent.archived;
        return archived();
      },
      assets: (_url, count) => {
        const snapshot = [
          day(1, { favourite: server.favourite }),
          day(2, { archived: server.archived }),
        ];
        if (count === 1) return page(snapshot);
        let release!: () => void;
        const done = new Promise<void>((resolve) => (release = resolve));
        gates.push({ snapshot, release, done });
        return done.then(() => page(snapshot));
      },
    });
    const list = await grid();
    await fireEvent.keyDown(list, { key: "Enter" });
    const first = await screen.findByRole("dialog", { name: label(1) });
    await fireEvent.click(
      within(first).getByRole("button", { name: "Favourite" }),
    );
    await waitFor(() => {
      expect(gates).toHaveLength(1);
    });
    await fireEvent.click(
      within(first).getByRole("button", { name: "Next photo" }),
    );
    const second = await screen.findByRole("dialog", { name: label(2) });
    await fireEvent.click(
      within(second).getByRole("button", { name: "Archive" }),
    );
    await waitFor(() => {
      expect(gates).toHaveLength(2);
    });

    // The read that started last answers first; the older one answers after it and is stale.
    gates[1]?.release();
    await gates[1]?.done;
    await new Promise((resolve) => setTimeout(resolve, 20));
    gates[0]?.release();
    await gates[0]?.done;
    await new Promise((resolve) => setTimeout(resolve, 20));

    // With no confirmed change left to speak for them, the photos show what the grid holds.
    await fireEvent.keyDown(
      within(second).getByRole("button", { name: "Unarchive" }),
      { key: "Escape" },
    );
    await waitFor(() => {
      expect(dialog()).toBeNull();
    });
    await fireEvent.keyDown(await grid(), { key: "Enter" });
    expect(
      within(await screen.findByRole("dialog", { name: label(2) })).getByRole(
        "button",
        { name: "Unarchive" },
      ),
    ).not.toBeNull();
  });

  it("a_failed_read_after_a_write_keeps_the_photos_on_screen", async () => {
    let reads = 0;
    open(albumPath(A), {
      detail: found,
      other: writes,
      assets: () => {
        reads += 1;
        return reads === 1
          ? page([day(1), day(2)])
          : problem("Photos are down", 500);
      },
    });
    const list = await grid();
    await fireEvent.keyDown(list, { key: "Enter" });
    const view = await screen.findByRole("dialog", { name: label(1) });

    await fireEvent.click(
      within(view).getByRole("button", { name: "Favourite" }),
    );
    await new Promise((resolve) => setTimeout(resolve, 30));

    expect(screen.getAllByRole("option")).toHaveLength(2);
    expect(screen.queryByText("Photos are down")).toBeNull();
    expect(dialog()).not.toBeNull();
  });

  it("leaving_the_album_closes_the_viewer", async () => {
    const app = open(albumPath(A), {
      detail: found,
      assets: () => page([day(1)]),
    });
    const list = await grid();
    await fireEvent.keyDown(list, { key: "Enter" });
    await screen.findByRole("dialog", { name: label(1) });

    app.ctx.navigate("/albums");

    await screen.findByRole("heading", { level: 1, name: "Albums" });
    expect(dialog()).toBeNull();
  });
});
