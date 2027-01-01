import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { ALBUMS_PATH } from "../src/albums.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { asset, json, open, problem } from "./albums-helpers.ts";

beforeAll(polyfillDialog);

const link = (n: number, extra: Record<string, unknown> = {}) => ({
  id: `stube:core:link:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  object: {
    id: asset(n),
    type: "photos/asset",
    title: `IMG ${String(n)}`,
    icon: "asset",
    deep_link: "/x",
  },
  role: "viewer",
  has_password: false,
  created_at: "2026-12-01T10:00:00Z",
  expires_at: "2026-12-08T10:00:00Z",
  ...extra,
});

function server(
  items: unknown[],
  ended: () => Response = () => new Response(null, { status: 204 }),
) {
  const deleted: string[] = [];
  const app = open(ALBUMS_PATH, {
    other: (url, init) => {
      if (
        url.pathname === "/api/v1/share-links" &&
        url.searchParams.get("mine") === "true"
      )
        return json({ items, next_cursor: null });
      if (
        url.pathname.startsWith("/api/v1/share-links/") &&
        init?.method === "DELETE"
      ) {
        deleted.push(decodeURIComponent(url.pathname.split("/").pop() ?? ""));
        return ended();
      }
      return undefined;
    },
  });
  return { app, deleted };
}

async function list() {
  await fireEvent.click(
    await screen.findByRole("button", { name: "Shared links" }),
  );
  return screen.findByRole("list", { name: "Shared links" });
}

describe("The maker's shared links", () => {
  it("lists_the_links_to_photos_with_their_picture_and_nothing_else", async () => {
    server([
      link(1, { has_password: true }),
      link(2, {
        object: {
          id: "stube:files:folder:x",
          type: "files/folder",
          title: "Folder",
          icon: "folder",
        },
      }),
    ]);
    const shown = await list();
    const rows = within(shown).getAllByRole("listitem");

    expect(rows).toHaveLength(1);
    expect(
      within(shown).getByRole("img", { name: "IMG 1" }).getAttribute("src"),
    ).toContain(
      "/api/photos/v1/assets/00000000-0000-7000-8000-000000000001/thumbnail/thumb",
    );
    expect(rows[0]?.textContent).toContain("Expires Dec 8, 2026");
    expect(rows[0]?.textContent).toContain("Password");
  });

  it("lists_the_newest_link_first", async () => {
    server([link(1), link(2, { created_at: "2026-12-03T10:00:00Z" })]);
    const shown = await list();

    expect(
      within(shown)
        .getAllByRole("img")
        .map((image) => image.getAttribute("alt")),
    ).toEqual(["IMG 2", "IMG 1"]);
  });

  it("keeps_a_link_whose_picture_is_gone", async () => {
    server([link(1)]);
    const shown = await list();
    await fireEvent.error(within(shown).getByRole("img", { name: "IMG 1" }));

    const empty = within(shown).getByRole("img", { name: "IMG 1" });
    expect(empty.tagName).toBe("SPAN");
    expect(empty.querySelector("use")?.getAttribute("href")).toContain(
      "#icon-photos",
    );
    expect(
      within(shown).getByRole("button", { name: "End link to IMG 1" }),
    ).not.toBeNull();
  });

  it("ends_a_link", async () => {
    const { deleted } = server([link(1), link(2)]);
    const shown = await list();
    await fireEvent.click(
      within(shown).getByRole("button", { name: "End link to IMG 1" }),
    );

    await waitFor(() => {
      expect(within(shown).getAllByRole("listitem")).toHaveLength(1);
    });
    expect(deleted).toEqual([link(1).id]);
  });

  it("keeps_a_link_that_could_not_be_ended", async () => {
    server([link(1)], () => problem("No", 500));
    const shown = await list();
    await fireEvent.click(
      within(shown).getByRole("button", { name: "End link to IMG 1" }),
    );

    await screen.findByText("The link could not be ended.");
    expect(within(shown).getAllByRole("listitem")).toHaveLength(1);
  });

  it("says_so_when_there_are_none", async () => {
    server([]);
    await fireEvent.click(
      await screen.findByRole("button", { name: "Shared links" }),
    );

    expect(await screen.findByText("No shared links")).not.toBeNull();
  });
});
