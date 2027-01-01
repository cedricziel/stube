import { beforeAll, describe, expect, it } from "vitest";
import { tick } from "svelte";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import {
  album,
  asset,
  detailOf,
  json,
  open,
  pageOf,
} from "./albums-helpers.ts";
import { albumPath } from "../src/albums.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

beforeAll(polyfillDialog);

const sidebar = () =>
  screen.getByRole("navigation", { name: "Photos sections" });
const row = (name: RegExp) => within(sidebar()).findByRole("button", { name });
const lists = (url: URL) =>
  url.searchParams.get("filter") === "shared"
    ? pageOf([album(2, { role: "viewer", shared: true, new_count: 3 })])
    : pageOf([album(1, { count: 12 })]);

describe("The Photos sidebar", () => {
  it("opens_an_album_from_the_sidebar", async () => {
    const app = open("/", { sidebar: lists, detail: () => json(detailOf(1)) });
    const entry = await row(/Album 1/);
    expect(entry.textContent).toContain("12");

    await fireEvent.click(entry);

    await waitFor(() => {
      expect(app.detailRequests()).toHaveLength(1);
    });
    expect((await row(/Album 1/)).getAttribute("aria-current")).toBe("page");
    expect(
      within(sidebar())
        .getByRole("button", { name: "Timeline" })
        .hasAttribute("aria-current"),
    ).toBe(false);
  });

  it("marks_what_is_new_in_shared_albums", async () => {
    open("/", { sidebar: lists });

    expect((await row(/Album 2/)).textContent).toContain("3 new");
    expect(
      within(sidebar()).getByRole("heading", { name: "Shared with me" }),
    ).toBeTruthy();
  });

  it("switches_to_favourites_and_names_the_place", async () => {
    const app = open("/", { sidebar: lists });

    await fireEvent.click(await row(/^Favourites$/));

    expect(
      await screen.findByRole("heading", { level: 1, name: "Favourites" }),
    ).toBeTruthy();
    expect(app.requests.some((request) => request.includes("favourite"))).toBe(
      true,
    );
  });

  it("a_guest_sees_views_and_no_albums", async () => {
    const app = open("/", {
      sidebar: lists,
      session: { kind: "user", role: "guest" },
    });

    expect(await row(/^Favourites$/)).toBeTruthy();
    expect(
      within(sidebar()).queryByRole("button", { name: /Album|New album/ }),
    ).toBeNull();
    expect(
      app.requests.filter((request) => request.includes("/albums")),
    ).toEqual([]);
  });

  it("creates_an_album_from_the_sidebar", async () => {
    open("/", { sidebar: lists });

    await fireEvent.click(await row(/New album/));

    expect(
      await screen.findByRole("dialog", { name: "New album" }),
    ).toBeTruthy();
  });

  it("says_up_to_date_only_when_every_phone_is", async () => {
    const report = (id: string, failed: number) => ({
      device_id: id,
      observed_ms: Date.now(),
      last_completed_ms: Date.now(),
      completed: true,
      done: 4,
      failed,
      queued: 0,
      skipped: 0,
      unread_shared: 0,
    });
    open("/", {
      sidebar: lists,
      other: (url) =>
        url.pathname === "/api/photos/v1/phone-backups"
          ? json({ reports: [report("a", 0), report("b", 1), report("c", 0)] })
          : undefined,
    });

    expect(await row(/1 of 3 phones needs a look/)).toBeTruthy();
  });

  it("shows_at_most_twelve_of_each_with_new_shared_ones_first", async () => {
    const many = (from: number, extra: (n: number) => object = () => ({})) =>
      Array.from({ length: 15 }, (_, i) => ({
        ...album(from + i),
        never_opened: false,
        new_count: 0,
        ...extra(i),
      }));
    const app = open("/", {
      sidebar: (url) => {
        const all =
          url.searchParams.get("filter") === "shared"
            ? many(40, (i) => (i === 14 ? { new_count: 2 } : {}))
            : many(10);
        return json({
          items: all.slice(0, Number(url.searchParams.get("limit"))),
          next_cursor: null,
        });
      },
    });

    await row(/Album 54/);
    const names = [
      ...document.querySelectorAll(".sidebar [data-album-row] .name"),
    ].map((el) => el.textContent);
    const numbered = (from: number, count: number) =>
      Array.from({ length: count }, (_, i) => `Album ${String(from + i)}`);
    expect(names).toEqual([
      ...numbered(10, 12),
      "Album 54",
      ...numbered(40, 11),
    ]);
    expect(app.requests).toContain(
      "/api/photos/v1/albums?filter=owned&limit=12",
    );
  });

  it("does_not_read_the_albums_for_each_photo_step", async () => {
    const app = open("/", { sidebar: lists });
    await row(/Album 2/);
    const reads = () =>
      app.requests.filter((request) =>
        request.startsWith("/api/photos/v1/albums?"),
      ).length;
    const before = reads();

    app.ctx.navigate(`/asset/${encodeURIComponent(asset(1))}`);
    app.ctx.navigate(`/asset/${encodeURIComponent(asset(2))}`);
    app.ctx.navigate("/");
    await tick();
    expect(reads()).toBe(before);

    app.ctx.navigate(albumPath(album(2).id));
    await waitFor(() => {
      expect(reads()).toBeGreaterThan(before);
    });
  });
});
