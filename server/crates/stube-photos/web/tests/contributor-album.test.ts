import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { held, settle } from "./album-remove-helpers.ts";
import { album, asset, detailOf, json, open, pageOf, photo, problem } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

beforeAll(polyfillDialog);

/** The caller of the test context, and the people of their household. */
const ME = "stube:core:account:00000000-0000-7000-8000-000000000001";
const SAM = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";
const ROBIN = "stube:core:account:0190aa00-0000-7000-8000-0000000000a2";
const PEOPLE = [
  { id: ME, display_name: "Ada", role: "member" },
  { id: SAM, display_name: "Sam", role: "owner" },
  { id: ROBIN, display_name: "Robin", role: "member" },
];
const SHARED = album(2, { title: "Lake", role: "contributor", owner: SAM, shared: true });
const SOME = { everyone: false, accounts: [SAM, ME, ROBIN] };

interface World {
  readonly detail?: Record<string, unknown>;
  readonly shared?: readonly unknown[];
  readonly people?: readonly unknown[];
  readonly add?: (count: number) => Response | Promise<Response>;
}

/** Sam's album as the caller, who may add to it, sees it; and two months of the caller's library. */
function server(path: string, world: World = {}) {
  const adds: { path: string; key: string | null; assets: unknown }[] = [];
  const page = open(path, {
    albums: (url) =>
      pageOf(
        url.searchParams.get("filter") === "shared" ? [...(world.shared ?? [SHARED])] : [album(1)],
      ),
    detail: (url) =>
      json(
        detailOf(url.pathname.endsWith("3") ? 3 : 2, {
          title: "Lake",
          role: "contributor",
          owner: SAM,
          audience: SOME,
          ...world.detail,
        }),
      ),
    timeline: (url) => {
      if (url.pathname.endsWith("/buckets"))
        return json({
          buckets: [
            { key: "2026-07", count: 2, etag: '"a"' },
            { key: "2026-06", count: 1, etag: '"b"' },
          ],
        });
      return json({ items: url.pathname.endsWith("2026-07") ? [photo(11), photo(12)] : [photo(13)] });
    },
    other: (url, init) => {
      if (url.pathname === "/api/v1/household/members")
        return json({ items: world.people ?? PEOPLE, next_cursor: null });
      if (init?.method === "POST" && url.pathname.endsWith("/assets")) {
        const { assets } = JSON.parse(init.body as string) as { assets: string[] };
        adds.push({
          path: url.pathname,
          key: new Headers(init.headers).get("idempotency-key"),
          assets,
        });
        return world.add?.(adds.length) ?? json({ added: assets, skipped: [] });
      }
      return undefined;
    },
  });
  return { ...page, adds };
}

const startAdding = async (): Promise<HTMLElement> => {
  await fireEvent.click(await screen.findByRole("button", { name: "Add photos" }));
  return screen.findByRole("dialog", { name: "Add photos to “Lake”" });
};
const at = (tiles: readonly HTMLElement[], index: number): HTMLElement => {
  const tile = tiles[index];
  if (!tile) throw new Error(`no photo ${String(index)}`);
  return tile;
};
const addButton = (dialog: HTMLElement) =>
  within(dialog).getByRole<HTMLButtonElement>("button", { name: /^(Add|Retry)/ });
const NOTE =
  "Sam and Robin can see what you add. Sam can share the album with more people later. Originals include where a photo was taken.";

describe("Adding to an album someone shares", () => {
  it("contributor_adds_photos", async () => {
    const page = server(albumPath(SHARED.id));
    const dialog = await startAdding();
    const tiles = await within(dialog).findAllByRole("option");
    expect(tiles).toHaveLength(3);
    expect(addButton(dialog).disabled).toBe(true);
    const reads = page.photoRequests().length;

    await fireEvent.click(at(tiles, 0));
    await fireEvent.click(at(tiles, 2));
    await waitFor(() => {
      expect(addButton(dialog).disabled).toBe(false);
    });
    await fireEvent.click(addButton(dialog));

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(page.adds).toMatchObject([
      { path: expect.stringContaining("000000000002/assets") as string, assets: [asset(11), asset(13)] },
    ]);
    expect(await screen.findByText("Added 2 photos.")).not.toBeNull();
    // The album shows them.
    await waitFor(() => {
      expect(page.photoRequests().length).toBeGreaterThan(reads);
    });
  });

  it("the_add_screen_names_who_sees_them", async () => {
    server(albumPath(SHARED.id));

    const dialog = await startAdding();

    expect(await within(dialog).findByText(NOTE)).not.toBeNull();
  });

  it("the_add_screen_names_the_whole_household", async () => {
    server(albumPath(SHARED.id), { detail: { audience: { everyone: true, accounts: [] } } });

    const dialog = await startAdding();

    expect(
      await within(dialog).findByText(/^Everyone in the household can see what you add\. Sam can share/),
    ).not.toBeNull();
  });

  it("people_without_a_name_are_counted", async () => {
    server(albumPath(SHARED.id), { people: [PEOPLE[1]] });

    const dialog = await startAdding();

    expect(await within(dialog).findByText(/^Sam and 1 other person can see what you add\./)).not.toBeNull();
  });

  it("nothing_is_added_while_who_sees_it_is_unknown", async () => {
    let reads = 0;
    const page = open(albumPath(SHARED.id), {
      detail: () => {
        reads += 1;
        // The screen reads the album first; the dialog then asks who can see it now.
        return reads === 2
          ? problem("Down", 503)
          : json(detailOf(2, { title: "Lake", role: "contributor", owner: SAM, audience: SOME }));
      },
      other: (url) =>
        url.pathname === "/api/v1/household/members"
          ? json({ items: PEOPLE, next_cursor: null })
          : undefined,
    });
    const dialog = await startAdding();
    await fireEvent.click(at(await within(dialog).findAllByRole("option"), 0));

    expect(await within(dialog).findByText("Who can see this album could not be loaded.")).not.toBeNull();
    expect(addButton(dialog).disabled).toBe(true);
    await fireEvent.click(within(dialog).getByRole("button", { name: "Try again" }));

    expect(await within(dialog).findByText(NOTE)).not.toBeNull();
    expect(addButton(dialog).disabled).toBe(false);
    expect(page.requests.some((request) => request.endsWith("/assets/remove"))).toBe(false);
  });

  it("a_person_turned_back_into_a_viewer_is_told_so", async () => {
    let reads = 0;
    open(albumPath(SHARED.id), {
      detail: () => {
        reads += 1;
        return json(
          detailOf(2, {
            title: "Lake",
            owner: SAM,
            ...(reads === 1 ? { role: "contributor", audience: SOME } : { role: "viewer" }),
          }),
        );
      },
    });

    const dialog = await startAdding();
    await fireEvent.click(at(await within(dialog).findAllByRole("option"), 0));

    expect(await within(dialog).findByText("You can no longer add photos to this album.")).not.toBeNull();
    expect(addButton(dialog).disabled).toBe(true);
  });

  it("a_lost_answer_is_tried_again_under_the_same_key", async () => {
    const page = server(albumPath(SHARED.id), {
      add: (count) => (count === 1 ? problem("Down", 503) : json({ added: [asset(11)], skipped: [] })),
    });
    const dialog = await startAdding();
    await within(dialog).findByText(NOTE);
    await fireEvent.click(at(await within(dialog).findAllByRole("option"), 0));
    await fireEvent.click(addButton(dialog));
    expect(await within(dialog).findByText("The photos couldn't be added")).not.toBeNull();

    await fireEvent.click(addButton(dialog));

    await waitFor(() => {
      expect(page.adds).toHaveLength(2);
    });
    expect(page.adds[1]).toEqual(page.adds[0]);
  });

  it("photos_added_after_another_album_was_opened_say_nothing_of_that_one", async () => {
    const answer = held();
    let sent = 0;
    const page = server(albumPath(SHARED.id), {
      add: () => {
        sent += 1;
        return answer.promise;
      },
    });
    const dialog = await startAdding();
    await within(dialog).findByText(NOTE);
    await fireEvent.click(at(await within(dialog).findAllByRole("option"), 0));
    await fireEvent.click(addButton(dialog));
    await waitFor(() => {
      expect(sent).toBe(1);
    });
    page.ctx.navigate(albumPath(album(3).id));
    await waitFor(() => {
      expect(page.detailRequests().at(-1)).toContain("000000000003");
    });
    await screen.findByRole("button", { name: "Add photos" });
    await settle();
    const reads = page.photoRequests().length;

    answer.resolve(json({ added: [asset(11)], skipped: [] }));
    await settle();

    expect(page.photoRequests()).toHaveLength(reads);
    expect(screen.queryByText("Added 1 photo.")).toBeNull();
  });

  it("the_keyboard_chooses_photos", async () => {
    server(albumPath(SHARED.id));
    const dialog = await startAdding();
    const grid = await within(dialog).findByRole("listbox", { name: "Your photos" });

    await fireEvent.keyDown(grid, { key: "ArrowRight" });
    await fireEvent.keyDown(grid, { key: " " });

    expect(
      within(dialog)
        .getAllByRole("option")
        .map((tile) => tile.getAttribute("aria-selected")),
    ).toEqual(["false", "true", "false"]);
    expect(within(dialog).getByText("1 selected")).not.toBeNull();
  });

  it("someone_who_may_only_look_is_offered_no_add_screen", async () => {
    server(albumPath(SHARED.id), { detail: { role: "viewer", audience: undefined } });

    await screen.findByRole("button", { name: "Leave album" });

    expect(screen.queryByRole("button", { name: "Add photos" })).toBeNull();
  });
});
