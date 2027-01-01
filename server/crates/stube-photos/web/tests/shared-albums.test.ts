import { describe, expect, it } from "vitest";
import { fireEvent, screen, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { album, json, open, pageOf } from "./albums-helpers.ts";

const SAM = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";
const MEMBERS = "/api/v1/household/members";

const shared = (n: number, extra: Record<string, unknown> = {}) =>
  album(n, { role: "viewer", owner: SAM, shared: true, ...extra });

/** The household's member list, and the albums by the list the request asks for. */
function server(sharedAlbums: unknown[], ownAlbums: unknown[] = [album(1)]) {
  return open("/albums", {
    albums: (url) =>
      pageOf(
        url.searchParams.get("filter") === "shared" ? sharedAlbums : ownAlbums,
      ),
    other: (url) =>
      url.pathname === MEMBERS
        ? json({
            items: [{ id: SAM, display_name: "Sam", role: "member" }],
            next_cursor: null,
          })
        : undefined,
  });
}

const choose = (name: string) =>
  fireEvent.click(screen.getByRole("button", { name }));

describe("Shared with me", () => {
  it("lists_the_albums_others_share_with_the_member_with_the_name_of_who_shared_them", async () => {
    const app = server([shared(2, { count: 3 })]);
    await screen.findByRole("button", { name: /Album 1/ });

    await choose("Shared with me");

    const tile = await screen.findByRole("button", { name: /Album 2/ });
    expect(tile.textContent).toContain("Shared by Sam · 3 items");
    expect(
      app.requests.some((request) => request.includes("filter=shared")),
    ).toBe(true);
    expect(
      within(screen.getByRole("region", { name: "Albums" })).queryByRole(
        "button",
        { name: "New album" },
      ),
    ).toBeNull();
  });

  it("a_tile_opens_the_album_route", async () => {
    const app = server([shared(2)]);
    await screen.findByRole("button", { name: /Album 1/ });
    await choose("Shared with me");

    await fireEvent.click(
      await screen.findByRole("button", { name: /Album 2/ }),
    );

    expect(app.ctx.calls.navigate).toEqual([
      { path: albumPath(shared(2).id), replace: false },
    ]);
  });

  it("an_empty_list_says_nothing_is_shared_yet", async () => {
    server([]);
    await screen.findByRole("button", { name: /Album 1/ });

    await choose("Shared with me");

    expect(
      await screen.findByText("Nothing shared with you yet"),
    ).not.toBeNull();
    expect(
      screen.getByText(
        "Albums people in your household share with you will appear here.",
      ),
    ).not.toBeNull();
  });

  it("without_the_household_s_names_the_count_stands_alone", async () => {
    open("/albums", {
      albums: (url) =>
        pageOf(
          url.searchParams.get("filter") === "shared"
            ? [shared(2, { count: 1 })]
            : [album(1)],
        ),
    });
    await screen.findByRole("button", { name: /Album 1/ });

    await choose("Shared with me");

    const tile = await screen.findByRole("button", { name: /Album 2/ });
    expect(tile.textContent).toContain("1 item");
    expect(tile.textContent).not.toContain("Shared by");
  });

  it("my_albums_goes_back_to_the_member_s_own_list", async () => {
    server([shared(2)]);
    await screen.findByRole("button", { name: /Album 1/ });
    await choose("Shared with me");
    await screen.findByRole("button", { name: /Album 2/ });

    await choose("My albums");

    expect(
      await screen.findByRole("button", { name: /Album 1/ }),
    ).not.toBeNull();
    expect(screen.queryByRole("button", { name: /Album 2/ })).toBeNull();
    expect(
      within(screen.getByRole("group", { name: "Albums to show" }))
        .getByRole("button", { name: "My albums" })
        .getAttribute("aria-pressed"),
    ).toBe("true");
  });

  it("a_member_with_no_album_of_their_own_starts_on_shared_with_me", async () => {
    server([shared(2)], []);

    expect(
      await screen.findByRole("button", { name: /Album 2/ }),
    ).not.toBeNull();
    expect(
      screen
        .getByRole("button", { name: "Shared with me" })
        .getAttribute("aria-pressed"),
    ).toBe("true");

    await choose("My albums");
    expect(await screen.findByText("No albums yet")).not.toBeNull();
  });

  it("with_nothing_shared_an_empty_member_stays_on_my_albums", async () => {
    server([], []);

    expect(await screen.findByText("No albums yet")).not.toBeNull();
    expect(
      screen
        .getByRole("button", { name: "My albums" })
        .getAttribute("aria-pressed"),
    ).toBe("true");
  });
});
