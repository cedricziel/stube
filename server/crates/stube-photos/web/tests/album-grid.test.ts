import { describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { album, detailOf, json, open, photo } from "./albums-helpers.ts";

const items = [
  photo(1, { w: 200, h: 100, taken_local: "2026-07-14 10:00:00.0" }),
  photo(2, { w: 100, h: 200, taken_local: "2026-07-12 10:00:00.0" }),
];

describe("The album's grid", () => {
  it("lays_photos_in_rows_in_their_own_proportions_across_days", async () => {
    open(albumPath(album(1).id), {
      detail: () => json(detailOf(1)),
      assets: () => json({ items, next_cursor: null }),
    });
    await waitFor(() => {
      expect(screen.getAllByRole("option")).toHaveLength(2);
    });
    const [wide, tall] = screen.getAllByRole("option");

    expect(tall?.style.top).toBe(wide?.style.top);
    expect(Number.parseFloat(wide?.style.width ?? "")).toBeCloseTo(
      4 * Number.parseFloat(tall?.style.width ?? ""),
      3,
    );
    // The tiles space themselves, so each says which corners it rounds.
    expect(wide?.classList.contains("flush")).toBe(true);
  });
});
