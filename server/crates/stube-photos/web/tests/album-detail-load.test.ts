import { describe, expect, it, vi } from "vitest";
import { fireEvent, screen } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { album, open, pageOf } from "./albums-helpers.ts";

// The album page's code cannot be fetched: offline, or a new version took its place.
vi.mock("../src/AlbumDetail.svelte", () => {
  throw new TypeError("Failed to fetch dynamically imported module");
});

describe("An album page that cannot be loaded", () => {
  it("says_so_on_a_direct_link_and_offers_the_way_back", async () => {
    const app = open(albumPath(album(1).id), {
      albums: () => pageOf([album(1)]),
    });

    expect((await screen.findByRole("alert")).textContent).toContain(
      "This part could not be loaded.",
    );
    expect(screen.getByRole("button", { name: "Reload" })).not.toBeNull();

    await fireEvent.click(
      screen.getByRole("button", { name: "Back to Albums" }),
    );

    expect(app.ctx.calls.navigate).toEqual([
      { path: "/albums", replace: false },
    ]);
  });
});
