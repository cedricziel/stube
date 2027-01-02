import { describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { contentsLine } from "../src/album-page-text.ts";
import { albumPath } from "../src/albums.ts";
import { album, detailOf, json, open, photo } from "./albums-helpers.ts";
import { hasMore } from "./near-end.ts";

const A = album(1).id;

const account = (n: number) =>
  `stube:core:account:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const names = ["Ada", "Bo", "Cy", "Dee", "Eli", "Fay"];
const members = () =>
  json({
    items: names.map((name, n) => ({
      id: account(n + 1),
      display_name: name,
      role: "member",
    })),
    next_cursor: null,
  });

const header = () => document.querySelector<HTMLElement>("[data-album-header]");
const theHeader = (): HTMLElement => {
  const node = header();
  if (!node) throw new Error("no header");
  return node;
};
const theCover = (): Element => {
  const image = theHeader().querySelector("img");
  if (!image) throw new Error("no cover");
  return image;
};
const show = (
  detail: Record<string, unknown>,
  items: unknown[],
  next: string | null = null,
  totals?: Record<string, unknown>,
) =>
  open(albumPath(A), {
    detail: () => json(detailOf(1, detail)),
    assets: () =>
      json({ items, next_cursor: next, ...(totals ? { totals } : {}) }),
    other: (url) => (url.pathname.endsWith("/members") ? members() : undefined),
  });
const items = [
  photo(1, { taken_local: "2026-07-14 10:00:00.0" }),
  photo(2, { taken_local: "2026-07-12 10:00:00.0" }),
  photo(3, { taken_local: "2026-07-13 10:00:00.0", kind: "video" }),
];

describe("The album's header", () => {
  it("shows_the_cover_with_the_title_the_dates_and_the_counts", async () => {
    show({ title: "Summer" }, items);

    await waitFor(() => {
      expect(header()?.textContent).toMatch(
        /July\s12\s–\u2060\s14,\s2026\s·\s2\sphotos, 1\svideo/,
      );
    });
    expect(
      within(theHeader()).getByRole("heading", { level: 1, name: "Summer" }),
    ).not.toBeNull();
    expect(header()?.querySelector("img")?.getAttribute("src")).toContain(
      `0001/thumbnail/preview`,
    );
  });

  it("says_the_totals_of_the_whole_album_while_more_is_still_to_come", async () => {
    show({}, items, "next", {
      photos: 4200,
      videos: 3,
      first_taken: "2025-12-30 9:00:00.0",
      last_taken: "2026-07-14 10:00:00.0",
    });

    await waitFor(() => {
      expect(header()?.textContent).toMatch(
        /December\s30,\s2025\s– July\s14,\s2026\s·\s4,200\sphotos, 3\svideos/,
      );
    });
  });

  it("says_no_count_where_the_server_gives_none_and_keeps_the_lines_place", async () => {
    show({}, items, "next");

    await waitFor(() => {
      expect(hasMore()).toBe(true);
    });
    expect(header()?.textContent).not.toMatch(/\d+\s(photo|video|item)/);
    expect(header()?.querySelector("[data-album-contents]")).not.toBeNull();
  });

  it("is_a_plain_surface_without_a_cover_or_when_it_cannot_be_shown", async () => {
    show({ cover: null }, items);
    await screen.findByRole("heading", { level: 1, name: "Album 1" });
    expect(header()?.querySelector("img")).toBeNull();
    expect(header()?.hasAttribute("data-plain")).toBe(true);
  });

  it("is_a_plain_surface_when_the_cover_cannot_be_shown", async () => {
    show({}, items);
    await waitFor(() => {
      expect(header()?.querySelector("img")).toBeTruthy();
    });
    await fireEvent.error(theCover());
    expect(header()?.querySelector("img")).toBeNull();
    expect(header()?.hasAttribute("data-plain")).toBe(true);
  });

  it("names_the_others_it_is_shared_with_as_initials_four_at_most", async () => {
    show(
      {
        audience: {
          everyone: false,
          accounts: names.map((_, n) => account(n + 1)),
        },
      },
      items,
    );

    await waitFor(() => {
      expect(header()?.textContent.replace(/\s+/g, " ")).toContain(
        "Shared with Bo, Cy, Dee, Eli, and Fay",
      );
    });
    const shown = [...(header()?.querySelectorAll("[data-initial]") ?? [])].map(
      (node) => node.textContent,
    );
    expect(shown).toEqual(["B", "C", "D", "E", "+1"]);
  });

  it("says_nothing_of_people_to_someone_who_is_not_told", async () => {
    show({ role: "viewer", owner: account(1) }, items);

    await screen.findByText("Shared by Ada");
    expect(header()?.textContent).not.toContain("Shared with");
    expect(header()?.querySelector("[data-initial]")).toBeNull();
  });
});

describe("The dates of a very large album", () => {
  it("are_found_without_passing_every_day_as_an_argument", () => {
    const many = Array.from({ length: 200_000 }, () => ({
      kind: "photo" as const,
      taken_local: "2026-07-12 10:00:00.0",
    }));

    expect(contentsLine(many, "en-US")).toBe(
      "July\u00a012,\u00a02026\u00a0· 200,000\u00a0photos",
    );
  });

  it("names_the_window_after_the_open_album_and_gives_the_name_back", async () => {
    const { ctx } = show({ title: "Summer" }, items);
    const named = () =>
      ctx.calls.window.filter(([call]) => call === "setTitle").at(-1)?.[1];

    await waitFor(() => {
      expect(named()).toBe("Photos · Summer");
    });
    ctx.navigate("/");
    await waitFor(() => {
      expect(named()).toBe("Photos");
    });
  });
});

describe("The dates of an album", () => {
  it.each([
    ["de-DE", "2026-07-12", "2026-07-19", "12.–19. Juli 2026"],
    ["de-DE", "2027-01-02", "2027-01-02", "2. Januar 2027"],
    ["de-DE", "2026-06-30", "2026-07-12", "30. Juni – 12. Juli 2026"],
    ["en-US", "2026-07-12", "2026-07-19", "July 12 – 19, 2026"],
  ])("are_written_out_in_%s_from_%s_to_%s", (locale, first, last, said) => {
    const line = contentsLine(
      [first, last].map((day) => ({
        kind: "photo" as const,
        taken_local: `${day} 10:00:00.0`,
      })),
      locale,
    );
    expect(
      line.split("·")[0]?.replaceAll("\u2060", "").replace(/\s/g, " ").trim(),
    ).toBe(said);
  });
});
