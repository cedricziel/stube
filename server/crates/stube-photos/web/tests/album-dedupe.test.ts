import { describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import {
  album,
  detailOf,
  json,
  open,
  pageOf,
  photo,
} from "./albums-helpers.ts";
import { nearEnd } from "./near-end.ts";

const A = album(1).id;

describe("A page that repeats what is shown", () => {
  it("duplicate_album_across_pages_listed_once", async () => {
    open("/albums", {
      albums: (url) =>
        url.searchParams.get("cursor") === "c1"
          ? pageOf([album(2), album(3)])
          : pageOf([album(1), album(2)], "c1"),
    });
    await screen.findByText("Album 1");

    await fireEvent.click(
      screen.getByRole("button", { name: "Show more albums" }),
    );

    await waitFor(() => {
      expect(screen.getAllByRole("listitem")).toHaveLength(3);
    });
    expect(screen.getAllByText("Album 2")).toHaveLength(1);
    expect(
      screen.getAllByRole("listitem").map((item) => item.textContent),
    ).toEqual([
      expect.stringContaining("Album 1"),
      expect.stringContaining("Album 2"),
      expect.stringContaining("Album 3"),
    ]);
  });

  it("duplicate_photo_across_pages_listed_once", async () => {
    open(albumPath(A), {
      detail: () => json(detailOf(1)),
      assets: (url) =>
        url.searchParams.get("cursor") === "c1"
          ? json({ items: [photo(2), photo(3)], next_cursor: null })
          : json({ items: [photo(1), photo(2)], next_cursor: "c1" }),
    });
    const list = await screen.findByRole("listbox", {
      name: "Photos in this album",
    });

    nearEnd();

    await waitFor(() => {
      expect(within(list).getAllByRole("option")).toHaveLength(3);
    });
    const ids = within(list)
      .getAllByRole("option")
      .map((option) => option.id);
    expect(new Set(ids).size).toBe(3);
  });
});
