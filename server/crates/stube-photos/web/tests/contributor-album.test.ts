import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { held, settle } from "./album-remove-helpers.ts";
import {
  album,
  asset,
  detailOf,
  json,
  open,
  pageOf,
  photo,
  problem,
} from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import "./near-end.ts";
import { chooseAction, offersAction } from "./album-action-helpers.ts";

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
const SHARED = album(2, {
  title: "Lake",
  role: "contributor",
  owner: SAM,
  shared: true,
});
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
        url.searchParams.get("filter") === "shared"
          ? [...(world.shared ?? [SHARED])]
          : [album(1)],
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
      return json({
        items: url.pathname.endsWith("2026-07")
          ? [photo(11), photo(12)]
          : [photo(13)],
      });
    },
    other: (url, init) => {
      if (url.pathname === "/api/v1/household/members")
        return json({ items: world.people ?? PEOPLE, next_cursor: null });
      if (init?.method === "POST" && url.pathname.endsWith("/assets")) {
        const { assets } = JSON.parse(init.body as string) as {
          assets: string[];
        };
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
  await fireEvent.click(
    await screen.findByRole("button", { name: "Add photos" }),
  );
  // The screen is fetched on first use, which a loaded machine does not always do within a second.
  return screen.findByRole(
    "dialog",
    { name: "Add photos to “Lake”" },
    { timeout: 5000 },
  );
};
const at = (tiles: readonly HTMLElement[], index: number): HTMLElement => {
  const tile = tiles[index];
  if (!tile) throw new Error(`no photo ${String(index)}`);
  return tile;
};
const addButton = (dialog: HTMLElement) =>
  within(dialog).getByRole<HTMLButtonElement>("button", {
    name: /^(Add|Retry)/,
  });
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
      {
        path: expect.stringContaining("000000000002/assets") as string,
        assets: [asset(11), asset(13)],
      },
    ]);
    expect(await screen.findByText("Added 2 photos.")).not.toBeNull();
    // The album shows them.
    await waitFor(() => {
      expect(page.photoRequests().length).toBeGreaterThan(reads);
    });
  });

  it("a_member_who_may_no_longer_add_is_told_so_and_the_album_says_so_too", async () => {
    const detail: Record<string, unknown> = {};
    server(albumPath(SHARED.id), {
      detail,
      add: () => {
        // Sam made the member a viewer while they were choosing.
        Object.assign(detail, { role: "viewer", audience: undefined });
        return problem("Forbidden", 403, "urn:stube:problem:forbidden");
      },
    });
    const dialog = await startAdding();
    await fireEvent.click(at(await within(dialog).findAllByRole("option"), 0));
    await waitFor(() => {
      expect(addButton(dialog).disabled).toBe(false);
    });
    await fireEvent.click(addButton(dialog));

    expect(
      await within(dialog).findByText("You can't add to that album any more"),
    ).not.toBeNull();
    expect(addButton(dialog).disabled).toBe(true);
    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Cancel" }),
    );

    await waitFor(() => {
      expect(screen.queryByRole("button", { name: "Add photos" })).toBeNull();
    });
    expect(
      await screen.findByRole("heading", { level: 1, name: "Lake" }),
    ).not.toBeNull();
    await waitFor(() => {
      expect(document.activeElement?.textContent).toBe("Lake");
    });
  });

  it("the_add_screen_names_who_sees_them", async () => {
    server(albumPath(SHARED.id));

    const dialog = await startAdding();

    expect(await within(dialog).findByText(NOTE)).not.toBeNull();
  });

  it("the_add_screen_names_the_whole_household", async () => {
    server(albumPath(SHARED.id), {
      detail: { audience: { everyone: true, accounts: [] } },
    });

    const dialog = await startAdding();

    expect(
      await within(dialog).findByText(
        /^Everyone in the household can see what you add\. Sam can share/,
      ),
    ).not.toBeNull();
  });

  it("people_without_a_name_are_counted", async () => {
    server(albumPath(SHARED.id), { people: [PEOPLE[1]] });

    const dialog = await startAdding();

    expect(
      await within(dialog).findByText(
        /^Sam and 1 other person can see what you add\./,
      ),
    ).not.toBeNull();
  });

  it("nothing_is_added_while_who_sees_it_is_unknown", async () => {
    let reads = 0;
    const page = open(albumPath(SHARED.id), {
      detail: () => {
        reads += 1;
        // The screen reads the album first; the dialog then asks who can see it now.
        return reads === 2
          ? problem("Down", 503)
          : json(
              detailOf(2, {
                title: "Lake",
                role: "contributor",
                owner: SAM,
                audience: SOME,
              }),
            );
      },
      other: (url) =>
        url.pathname === "/api/v1/household/members"
          ? json({ items: PEOPLE, next_cursor: null })
          : undefined,
    });
    const dialog = await startAdding();
    await fireEvent.click(at(await within(dialog).findAllByRole("option"), 0));

    expect(
      await within(dialog).findByText(
        "Who can see this album could not be loaded.",
      ),
    ).not.toBeNull();
    expect(addButton(dialog).disabled).toBe(true);
    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Try again" }),
    );

    expect(await within(dialog).findByText(NOTE)).not.toBeNull();
    expect(addButton(dialog).disabled).toBe(false);
    expect(
      page.requests.some((request) => request.endsWith("/assets/remove")),
    ).toBe(false);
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
            ...(reads === 1
              ? { role: "contributor", audience: SOME }
              : { role: "viewer" }),
          }),
        );
      },
    });

    const dialog = await startAdding();
    await fireEvent.click(at(await within(dialog).findAllByRole("option"), 0));

    expect(
      await within(dialog).findByText(
        "You can no longer add photos to this album.",
      ),
    ).not.toBeNull();
    expect(addButton(dialog).disabled).toBe(true);
  });

  it("a_lost_answer_is_tried_again_under_the_same_key", async () => {
    const page = server(albumPath(SHARED.id), {
      add: (count) =>
        count === 1
          ? problem("Down", 503)
          : json({ added: [asset(11)], skipped: [] }),
    });
    const dialog = await startAdding();
    await within(dialog).findByText(NOTE);
    await fireEvent.click(at(await within(dialog).findAllByRole("option"), 0));
    await fireEvent.click(addButton(dialog));
    expect(
      await within(dialog).findByText("The photos couldn't be added"),
    ).not.toBeNull();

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
    const grid = await within(dialog).findByRole("listbox", {
      name: "Your photos",
    });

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
    server(albumPath(SHARED.id), {
      detail: { role: "viewer", audience: undefined },
    });

    await offersAction("Leave album");

    expect(screen.queryByRole("button", { name: "Add photos" })).toBeNull();
  });
});

describe("Adding to one's own album", () => {
  const own = (audience: unknown, extra: Record<string, unknown> = {}) => ({
    detail: { role: "owner", owner: ME, audience, ...extra },
  });

  it("the_owner_adds_photos_and_reads_who_sees_them", async () => {
    const page = server(
      albumPath(SHARED.id),
      own({ everyone: false, accounts: [SAM, ROBIN] }),
    );
    const dialog = await startAdding();
    expect(
      await within(dialog).findByText(
        "Sam and Robin can see what you add. Originals include where a photo was taken.",
      ),
    ).not.toBeNull();

    await fireEvent.click(at(await within(dialog).findAllByRole("option"), 1));
    await fireEvent.click(addButton(dialog));

    await waitFor(() => {
      expect(page.adds).toMatchObject([{ assets: [asset(12)] }]);
    });
    expect(await screen.findByText("Added 1 photo.")).not.toBeNull();
  });

  it("an_album_for_the_whole_household_says_so_to_its_owner", async () => {
    server(albumPath(SHARED.id), own({ everyone: true, accounts: [] }));

    expect(
      await within(await startAdding()).findByText(
        "Everyone in the household can see what you add. Originals include where a photo was taken.",
      ),
    ).not.toBeNull();
  });

  it("an_album_nobody_else_can_see_says_only_that", async () => {
    server(albumPath(SHARED.id), own({ everyone: false, accounts: [] }));
    const dialog = await startAdding();

    expect(
      await within(dialog).findByText("Nobody else can see this album now."),
    ).not.toBeNull();

    await fireEvent.click(at(await within(dialog).findAllByRole("option"), 0));
    expect(addButton(dialog).disabled).toBe(false);
  });

  it("a_server_that_does_not_say_who_sees_the_album_offers_no_add_screen", async () => {
    server(albumPath(SHARED.id), own(undefined));

    await offersAction("Edit album");

    expect(screen.queryByRole("button", { name: "Add photos" })).toBeNull();
  });

  it("adding_reads_the_owners_numbers_again", async () => {
    let added = false;
    let readsAfter = 0;
    open("/albums", {
      albums: () => pageOf([album(2, { title: "Lake", count: added ? 8 : 5 })]),
      detail: () => {
        if (added) readsAfter += 1;
        return json(
          detailOf(2, {
            title: "Lake",
            owner: ME,
            audience: SOME,
            revision: added ? 2 : 1,
          }),
        );
      },
      timeline: (url) =>
        url.pathname.endsWith("/buckets")
          ? json({ buckets: [{ key: "2026-07", count: 1, etag: '"a"' }] })
          : json({ items: [photo(11)] }),
      other: (url, init) => {
        if (url.pathname === "/api/v1/household/members")
          return json({ items: PEOPLE, next_cursor: null });
        if (init?.method !== "POST" || !url.pathname.endsWith("/assets"))
          return undefined;
        added = true;
        return json({ added: [asset(11)], skipped: [] });
      },
    });
    await fireEvent.click(await screen.findByText("5 items"));
    const dialog = await startAdding();
    await within(dialog).findByText(/can see what you add/);
    await fireEvent.click(at(await within(dialog).findAllByRole("option"), 0));
    await fireEvent.click(addButton(dialog));
    await screen.findByText("Added 1 photo.");

    // How many photos others do not see comes with the album.
    await waitFor(() => {
      expect(readsAfter).toBe(1);
    });
    await fireEvent.click(
      screen.getByRole("button", { name: "Back to Albums" }),
    );

    expect(await screen.findByText("8 items")).not.toBeNull();
  });
});

const by = (n: number, adder: string) => photo(n, { added_by: adder });
const GONE = "stube:core:account:0190aa00-0000-7000-8000-0000000000af";

/** The album with photos of the caller (1), Sam (2) and someone who left (3); it removes as the server does. */
function filled(
  detail: Record<string, unknown> = {},
  shares: readonly unknown[] = [],
  pages = 1,
) {
  let present = [by(1, ME), by(2, SAM), by(3, GONE)];
  const removals: string[][] = [];
  const page = open(albumPath(SHARED.id), {
    detail: () =>
      json(
        detailOf(2, {
          title: "Lake",
          role: "contributor",
          owner: SAM,
          audience: SOME,
          ...detail,
        }),
      ),
    assets: (url) => {
      const at = Number(url.searchParams.get("cursor") ?? "0");
      return at === 0
        ? pageOf(present, pages > 1 ? "1" : null)
        : pageOf([by(10 + at, ME)], at + 1 < pages ? String(at + 1) : null);
    },
    other: (url, init) => {
      if (url.pathname === "/api/v1/household/members")
        return json({ items: PEOPLE, next_cursor: null });
      if (url.pathname === "/api/v1/shares" && url.searchParams.has("subject"))
        return json({ items: shares, next_cursor: null });
      if (init?.method === "POST" && url.pathname.endsWith("/assets/remove")) {
        const { assets } = JSON.parse(init.body as string) as {
          assets: string[];
        };
        removals.push(assets);
        present = present.filter((item) => !assets.includes(item.id));
        return json({ removed: assets, skipped: [] });
      }
      return undefined;
    },
  });
  return { ...page, removals };
}

const tiles = async (): Promise<HTMLElement[]> =>
  within(
    await screen.findByRole("listbox", { name: "Photos in this album" }),
  ).getAllByRole("option");
/** Opens the photo at `index` and answers with the viewer. */
const view = async (index: number): Promise<HTMLElement> => {
  await fireEvent.click(at(await tiles(), index));
  return screen.findByRole("dialog");
};
const removeIn = (dialog: HTMLElement) =>
  within(dialog).queryByRole("button", { name: "Remove from album" });

describe("Who added a photo", () => {
  it("names_who_added_a_photo", async () => {
    filled();
    const dialog = await view(0);

    expect(
      await within(dialog).findByText("1 of 3 loaded · Added by you"),
    ).not.toBeNull();
    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Next photo" }),
    );
    expect(
      await within(dialog).findByText("2 of 3 loaded · Added by Sam"),
    ).not.toBeNull();
    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Next photo" }),
    );
    expect(
      await within(dialog).findByText(
        "3 of 3 loaded · Added by someone who left",
      ),
    ).not.toBeNull();
  });

  it("a_server_that_does_not_say_who_added_a_photo_shows_nothing_of_it", async () => {
    open(albumPath(SHARED.id), {
      detail: () => json(detailOf(2, { role: "viewer", owner: SAM })),
      assets: () => pageOf([photo(1)]),
    });

    const dialog = await view(0);

    expect(within(dialog).getByText("1 of 1 loaded")).not.toBeNull();
    expect(removeIn(dialog)).toBeNull();
  });
});

describe("Taking photos out of a shared album", () => {
  it("removes_only_own_photos", async () => {
    const page = filled();
    const dialog = await view(0);
    expect(removeIn(dialog)).not.toBeNull();
    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Next photo" }),
    );
    expect(removeIn(dialog)).toBeNull();
    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Previous photo" }),
    );

    await fireEvent.click(
      await within(dialog).findByRole("button", { name: "Remove from album" }),
    );

    await waitFor(() => {
      expect(page.removals).toEqual([[asset(1)]]);
    });
    await waitFor(async () => {
      expect(await tiles()).toHaveLength(2);
    });
  });

  it("a_photo_someone_else_added_too_stays_under_their_name", async () => {
    let taken = false;
    open(albumPath(SHARED.id), {
      detail: () =>
        json(
          detailOf(2, {
            title: "Lake",
            role: "contributor",
            owner: SAM,
            audience: SOME,
          }),
        ),
      assets: () => pageOf([by(1, taken ? ROBIN : ME), by(2, SAM)]),
      other: (url, init) => {
        if (url.pathname === "/api/v1/household/members")
          return json({ items: PEOPLE, next_cursor: null });
        if (init?.method !== "POST" || !url.pathname.endsWith("/assets/remove"))
          return undefined;
        taken = true;
        return json({ removed: [asset(1)], skipped: [] });
      },
    });
    await fireEvent.click(
      await within(await view(0)).findByRole("button", {
        name: "Remove from album",
      }),
    );
    await waitFor(() => {
      expect(taken).toBe(true);
    });

    await waitFor(async () => {
      expect(await tiles()).toHaveLength(2);
    });
    await fireEvent.click(await screen.findByRole("button", { name: "Close" }));
    expect(
      await within(await view(0)).findByText("1 of 2 loaded · Added by Robin"),
    ).not.toBeNull();
  });

  it("removes_only_a_choice_of_own_photos", async () => {
    const page = filled();
    await tiles();
    await fireEvent.click(screen.getByRole("button", { name: "Select" }));
    const remove = () =>
      screen.getByRole<HTMLButtonElement>("button", {
        name: "Remove from album",
      });

    await fireEvent.click(at(await tiles(), 0));
    await fireEvent.click(at(await tiles(), 2), { shiftKey: true });
    expect(remove().disabled).toBe(true);
    await fireEvent.click(at(await tiles(), 1));
    await fireEvent.click(remove());

    await waitFor(() => {
      expect(page.removals).toEqual([[asset(1), asset(3)]]);
    });
  });

  it("someone_turned_back_into_a_viewer_can_still_take_theirs_out", async () => {
    filled({ role: "viewer", audience: undefined });

    expect(removeIn(await view(0))).not.toBeNull();
  });

  it("the_owner_takes_out_any_photo_and_is_told_whose_library_keeps_it", async () => {
    const page = filled({ role: "owner", owner: ME });
    const dialog = await view(1);
    expect(
      await within(dialog).findByText("2 of 3 loaded · Added by Sam"),
    ).not.toBeNull();

    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Remove from album" }),
    );

    await waitFor(() => {
      expect(page.removals).toEqual([[asset(2)]]);
    });
    expect(
      await within(dialog).findByText(
        "Removed from this album. It's still in the library of the person who added it.",
      ),
    ).not.toBeNull();
  });

  it("a_photo_of_someone_else_offers_no_favourite", async () => {
    filled({ role: "owner", owner: ME });
    const dialog = await view(0);
    expect(
      within(dialog).getByRole("button", { name: "Favourite" }),
    ).not.toBeNull();

    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Next photo" }),
    );

    await waitFor(() => {
      expect(
        within(dialog).queryByRole("button", { name: "Favourite" }),
      ).toBeNull();
    });
  });
});

describe("Leaving an album one added to", () => {
  const mine = {
    id: "stube:core:share:0190aa00-0000-7000-8000-0000000000b1",
    object: { id: SHARED.id },
    subject: ME,
    role: "contributor",
  };
  const everyone = {
    ...mine,
    id: "stube:core:share:0190aa00-0000-7000-8000-0000000000b2",
    subject: "stube:core:household:1",
  };
  const ask = async (): Promise<HTMLElement> => {
    await chooseAction("Leave album");
    const dialog = await screen.findByRole("dialog", { name: "Leave album" });
    // The dialog is there first; what leaving means is looked up behind it.
    await waitFor(() => {
      expect(
        within(dialog).getByRole("button", { name: "Leave" }),
      ).toHaveProperty("disabled", false);
    });
    return dialog;
  };

  it("leaving_says_what_others_lose", async () => {
    filled({}, [mine], 3);

    const dialog = await ask();

    expect(
      within(dialog).getByText(
        "Leave “Lake”? You will no longer see it. Others will no longer see the 3 photos you added, until the album is shared with you again.",
      ),
    ).not.toBeNull();
  });

  it("photos_others_do_not_see_anyway_are_not_counted", async () => {
    filled({ not_shown_to_others: 2 }, [mine], 3);

    expect(
      within(await ask()).getByText(/no longer see the photo you added, until/),
    ).not.toBeNull();
  });

  it("leaving_the_household_share_says_what_others_lose_too", async () => {
    filled({}, [mine, everyone], 3);

    expect(
      within(await ask()).getByText(
        /no longer see the 3 photos you added, until/,
      ),
    ).not.toBeNull();
  });
});
