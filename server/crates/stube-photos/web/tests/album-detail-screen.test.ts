import { describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import {
  album,
  detailOf,
  json,
  open,
  pageOf,
  problem,
} from "./albums-helpers.ts";

const A = album(1).id;
const B = album(2).id;
const UUID_A = A.slice(A.lastIndexOf(":") + 1);
const nav = () => screen.getByRole("navigation", { name: "Photos sections" });
const heading = (name: string) =>
  screen.findByRole("heading", { level: 1, name });

const found = (url: URL) =>
  json(detailOf(url.pathname.endsWith(UUID_A) ? 1 : 2));

describe("Album tiles", () => {
  it("album_tile_is_a_button_that_opens_the_album_route", async () => {
    const app = open("/albums", {
      albums: () => pageOf([album(1), album(2)]),
      detail: found,
    });

    const tile = await screen.findByRole("button", { name: /Album 2/ });
    await fireEvent.click(tile);

    expect(app.ctx.calls.navigate).toEqual([
      { path: albumPath(B), replace: false },
    ]);
    expect(await heading("Album 2")).not.toBeNull();
  });
});

describe("Album detail screen", () => {
  it("direct_entry_reads_only_the_album", async () => {
    const app = open(albumPath(A), {
      detail: found,
      albums: () => pageOf([album(1)]),
    });

    expect(await heading("Album 1")).not.toBeNull();

    expect(app.detailRequests()).toEqual([`/api/photos/v1/albums/${UUID_A}`]);
    expect(app.albumRequests()).toEqual([]);
    expect(app.requests.some((request) => request.includes("timeline"))).toBe(
      false,
    );
  });

  it("detail_shows_the_title_and_description_and_no_total", async () => {
    open(albumPath(A), {
      detail: () =>
        json(detailOf(1, { title: "Summer", description: "By the sea" })),
    });

    expect(await heading("Summer")).not.toBeNull();

    expect(screen.getByText("By the sea")).not.toBeNull();
    expect(document.body.textContent).not.toMatch(/\d+\s+photos?/i);
  });

  it("detail_failure_offers_try_again_and_back", async () => {
    const app = open(albumPath(A), {
      detail: (_, count) =>
        count === 1
          ? problem("The album could not be loaded", 500)
          : json(detailOf(1)),
    });

    expect(
      await screen.findByText("The album could not be loaded"),
    ).not.toBeNull();
    expect(
      screen.getByRole("button", { name: "Back to Albums" }),
    ).not.toBeNull();

    await fireEvent.click(screen.getByRole("button", { name: "Try again" }));

    expect(await heading("Album 1")).not.toBeNull();
    expect(app.detailRequests()).toHaveLength(2);
  });

  it.each([
    [
      "a missing album",
      () => problem("Not found", 404, "urn:stube:problem:not-found"),
    ],
    [
      "a forbidden album, worded alike",
      () => problem("Forbidden", 403, "urn:stube:problem:forbidden"),
    ],
  ])("%s says the album isn't available", async (_, answer) => {
    open(albumPath(A), { detail: answer });

    expect(await heading("This album isn't available")).not.toBeNull();

    expect(
      screen.getByRole("button", { name: "Back to Albums" }),
    ).not.toBeNull();
    expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
  });

  it.each([
    ["an invalid id", "/albums/not-an-album"],
    ["an extra segment", `${albumPath(A)}/photos`],
    ["an encoded slash", "/albums/stube%3Aphotos%2Falbum"],
  ])("%s says the album isn't available without a request", async (_, path) => {
    const app = open(path, { detail: found });

    expect(await heading("This album isn't available")).not.toBeNull();

    expect(app.detailRequests()).toEqual([]);
  });

  it("back_goes_to_the_albums_list", async () => {
    const app = open(albumPath(A), {
      detail: found,
      albums: () => pageOf([album(1), album(2)]),
    });
    await heading("Album 1");

    await fireEvent.click(
      screen.getByRole("button", { name: "Back to Albums" }),
    );

    expect(app.ctx.calls.navigate).toEqual([
      { path: "/albums", replace: false },
    ]);
    expect(
      await screen.findByRole("heading", { level: 1, name: "Albums" }),
    ).not.toBeNull();
    expect(
      await screen.findByRole("button", { name: /Album 2/ }),
    ).not.toBeNull();
  });

  it("the_albums_tab_stays_current_on_an_album", async () => {
    open(albumPath(A), { detail: found });
    await heading("Album 1");

    expect(
      within(nav())
        .getByRole("button", { name: "All albums" })
        .getAttribute("aria-current"),
    ).toBe("page");
    expect(
      within(nav())
        .getByRole("button", { name: "Timeline" })
        .getAttribute("aria-current"),
    ).toBeNull();
  });

  it("a_link_session_on_an_album_route_gets_the_timeline", async () => {
    const app = open(albumPath(A), {
      session: { kind: "link", role: "viewer" },
      detail: found,
    });

    expect(
      await screen.findByRole("listbox", { name: "Photo timeline" }),
    ).not.toBeNull();

    expect(app.ctx.calls.navigate).toEqual([{ path: "/", replace: true }]);
    expect(app.detailRequests()).toEqual([]);
    expect(
      screen.queryByRole("navigation", { name: "Photos sections" }),
    ).toBeNull();
  });

  it("an_album_answer_after_leaving_the_album_is_ignored", async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    const app = open(albumPath(A), {
      detail: () => gate.then(() => json(detailOf(1))),
      albums: () => pageOf([album(2)]),
    });
    await waitFor(() => {
      expect(app.detailRequests()).toHaveLength(1);
    });

    app.ctx.navigate("/albums");
    await screen.findByRole("button", { name: /Album 2/ });
    release();
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(screen.queryByRole("heading", { name: "Album 1" })).toBeNull();
    expect(
      screen.getByRole("heading", { level: 1, name: "Albums" }),
    ).not.toBeNull();
  });

  it("a_slow_answer_for_the_album_left_does_not_replace_the_one_on_screen", async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    const app = open(albumPath(A), {
      detail: (url) =>
        url.pathname.endsWith(UUID_A)
          ? gate.then(() => json(detailOf(1)))
          : json(detailOf(2)),
    });
    await waitFor(() => {
      expect(app.detailRequests()).toHaveLength(1);
    });

    app.ctx.navigate(albumPath(B));
    expect(await heading("Album 2")).not.toBeNull();
    release();
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe(
      "Album 2",
    );
    expect(screen.queryByRole("heading", { name: "Album 1" })).toBeNull();
  });
});
