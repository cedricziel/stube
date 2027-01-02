import { afterEach, beforeAll, beforeEach, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { features } from "../src/features.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { A, held, settle } from "./album-remove-helpers.ts";
import { album, detailOf, json, open, pageOf } from "./albums-helpers.ts";
import { offersAction } from "./album-action-helpers.ts";

beforeAll(() => {
  polyfillDialog();
  // jsdom lays nothing out, so an opened list has nothing to scroll.
  Element.prototype.scrollIntoView = () => undefined;
});
beforeEach(() => {
  features.sharing = true;
});
afterEach(() => {
  features.sharing = false;
});

/** An album with the household's side of sharing answered; `extra` is what the album read adds. */
function server(extra: Record<string, unknown> = {}, shares: unknown[] = []) {
  return open(albumPath(A), {
    detail: () => json(detailOf(1, extra)),
    other: (url) => {
      if (url.pathname === "/api/v1/authz/check")
        return json({ allowed: true });
      if (
        url.pathname === "/api/v1/shares" &&
        url.searchParams.get("object") === A
      )
        return json({ items: shares, next_cursor: null });
      if (url.pathname === "/api/v1/household/members")
        return json({
          items: [
            {
              id: "stube:core:account:0190aa00-0000-7000-8000-0000000000a1",
              display_name: "Sam",
              role: "member",
            },
          ],
          next_cursor: null,
        });
      return undefined;
    },
  });
}

const openShare = async () => {
  await fireEvent.click(await screen.findByRole("button", { name: "Share" }));
  return screen.findByRole("dialog", { name: /Share “Album 1”/ });
};

describe("The share screen of an album", () => {
  it("share_screen_says_how_many_photos_are_not_shown", async () => {
    server({ not_shown_to_others: 3 });

    const dialog = await openShare();

    expect(
      await within(dialog).findByText(
        "3 photos are not shown to others. They only see photos you can edit and have not hidden.",
      ),
    ).not.toBeNull();
  });

  it("one_photo_is_said_in_the_singular", async () => {
    server({ not_shown_to_others: 1 });

    const dialog = await openShare();

    expect(
      await within(dialog).findByText(
        "1 photo is not shown to others. They only see photos you can edit and have not hidden.",
      ),
    ).not.toBeNull();
  });

  it("stop_sharing_asks_first", async () => {
    const sam = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";
    server({}, [
      {
        id: "stube:core:share:0190aa00-0000-7000-8000-000000000071",
        subject: sam,
        role: "viewer",
      },
    ]);
    const dialog = await openShare();

    await fireEvent.click(
      await within(dialog).findByRole("button", {
        name: "Remove access for Sam",
      }),
    );

    expect(
      within(dialog).getByText(
        "Stop sharing with Sam? They lose the album, and the others no longer see what they added.",
      ),
    ).not.toBeNull();
    expect(
      within(dialog).getByRole("button", { name: "Stop sharing" }),
    ).not.toBeNull();
  });

  const SAM = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";
  const HOUSEHOLD = "stube:core:household:00000000-0000-7000-8000-000000000002";
  const shareOf = (at: number, subject: string, role: string) => ({
    id: `stube:core:share:0190aa00-0000-7000-8000-00000000008${String(at)}`,
    subject,
    role,
    ...(subject === HOUSEHOLD ? { audience: "members" } : {}),
  });
  const askToRemove = async (name: string) => {
    const dialog = await openShare();
    const row = (
      await within(dialog).findByText(name, { selector: ".who" })
    ).closest("li");
    if (!row) throw new Error("no row");
    await fireEvent.click(
      within(row).getByRole("button", { name: `Remove access for ${name}` }),
    );
    return dialog;
  };

  it("somebody_the_household_share_still_covers_is_not_said_to_lose_the_album", async () => {
    server({}, [shareOf(1, SAM, "viewer"), shareOf(2, HOUSEHOLD, "viewer")]);

    const dialog = await askToRemove("Sam");

    expect(
      within(dialog).getByText(
        "Stop sharing with Sam? They can still see the album through “Everyone in the household”.",
      ),
    ).not.toBeNull();
  });

  it("says_when_they_can_no_longer_add", async () => {
    server({ audience: { everyone: false, accounts: [] } }, [
      shareOf(1, SAM, "contributor"),
      shareOf(2, HOUSEHOLD, "viewer"),
    ]);

    const dialog = await askToRemove("Sam");

    expect(
      within(dialog).getByText(
        "Stop sharing with Sam? They can still see the album through “Everyone in the household”. They can no longer add to it.",
      ),
    ).not.toBeNull();
  });

  it("people_shared_with_by_name_keep_the_album_without_the_household_share", async () => {
    server({}, [shareOf(1, SAM, "viewer"), shareOf(2, HOUSEHOLD, "viewer")]);

    const dialog = await askToRemove("Everyone in the household");

    expect(
      within(dialog).getByText(
        "Stop sharing with everyone in the household? People you chose by name keep the album. The others lose it, and what they added is no longer shown.",
      ),
    ).not.toBeNull();
  });

  it("says_that_a_phones_backup_may_add_and_share", async () => {
    server({});

    const dialog = await openShare();

    expect(
      within(dialog).getByText(
        "If a phone’s backup fills this album, new photos are added and shared too, with their location.",
      ),
    ).not.toBeNull();
  });

  it("when_others_see_every_photo_it_says_so", async () => {
    server({ not_shown_to_others: 0 });

    const dialog = await openShare();

    expect(
      await within(dialog).findByText("Others see every photo in this album."),
    ).not.toBeNull();
    expect(within(dialog).queryByText(/not shown to others/)).toBeNull();
  });

  it("before_the_first_share_nothing_is_counted", async () => {
    server({});

    const dialog = await openShare();
    await within(dialog).findByRole("button", { name: "Share" });

    expect(
      within(dialog).queryByText(/not shown to others|see every photo/),
    ).toBeNull();
  });

  it("it_offers_everyone_in_the_household_with_the_note_on_later_members_and_no_links", async () => {
    server({ not_shown_to_others: 0 });

    const dialog = await openShare();

    expect(
      await within(dialog).findByText(
        "“Everyone in the household” also includes people who join later. Guests cannot see it.",
      ),
    ).not.toBeNull();
    expect(
      within(dialog).queryByRole("button", { name: "Create link" }),
    ).toBeNull();
  });

  it("the_count_is_read_again_after_a_share", async () => {
    const SAM = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";
    let shared = false;
    open(albumPath(A), {
      detail: () => json(detailOf(1, shared ? { not_shown_to_others: 2 } : {})),
      other: (url, init) => {
        if (url.pathname === "/api/v1/authz/check")
          return json({ allowed: true });
        if (url.pathname === "/api/v1/shares" && init?.method === "POST") {
          shared = true;
          return json({}, { status: 201 });
        }
        if (url.pathname === "/api/v1/shares")
          return json({ items: [], next_cursor: null });
        if (url.pathname === "/api/v1/household/members")
          return json({
            items: [{ id: SAM, display_name: "Sam", role: "member" }],
            next_cursor: null,
          });
        return undefined;
      },
    });

    const dialog = await openShare();
    await within(dialog).findByRole("button", { name: "Share" });
    await fireEvent.click(
      await within(dialog).findByRole("button", { name: "Share" }),
    );

    expect(
      await within(dialog).findByText(
        "2 photos are not shown to others. They only see photos you can edit and have not hidden.",
      ),
    ).not.toBeNull();
  });

  it("back_on_the_list_the_card_says_it_is_shared", async () => {
    let shared = false;
    open("/albums", {
      albums: () => pageOf([album(1, { shared })]),
      detail: () => json(detailOf(1)),
      other: (url, init) => {
        if (url.pathname === "/api/v1/authz/check")
          return json({ allowed: true });
        if (url.pathname === "/api/v1/shares" && init?.method === "POST") {
          shared = true;
          return json({}, { status: 201 });
        }
        if (url.pathname === "/api/v1/shares")
          return json({ items: [], next_cursor: null });
        if (url.pathname === "/api/v1/household/members")
          return json({
            items: [
              {
                id: "stube:core:account:0190aa00-0000-7000-8000-0000000000a1",
                display_name: "Sam",
                role: "member",
              },
            ],
            next_cursor: null,
          });
        return undefined;
      },
    });
    await fireEvent.click(
      await screen.findByRole("button", { name: /Album 1/ }),
    );

    const dialog = await openShare();
    await fireEvent.click(
      await within(dialog).findByRole("button", { name: "Share" }),
    );
    await waitFor(() => {
      expect(shared).toBe(true);
    });
    await fireEvent.click(within(dialog).getByRole("button", { name: "Done" }));
    await fireEvent.click(
      screen.getByRole("button", { name: "Back to Albums" }),
    );

    expect(await screen.findByText("1 item · Shared")).not.toBeNull();
  });

  it("offers_view_and_add", async () => {
    server({ audience: { everyone: false, accounts: [] } });

    const dialog = await openShare();
    const access = await within(dialog).findByRole("combobox", {
      name: "Access",
    });

    expect(access.textContent).toContain("Can view");
    expect(access.textContent).not.toContain("add");
    await fireEvent.click(access);
    expect(
      within(dialog)
        .getAllByRole("option")
        .map((option) => option.textContent.trim()),
    ).toEqual(["Can view", "Can view and add"]);
  });

  it("a_server_that_does_not_offer_adding_is_shared_with_for_looking_only", async () => {
    server({}, [
      {
        id: "stube:core:share:0190aa00-0000-7000-8000-0000000000b1",
        object: { id: A },
        subject: "stube:core:account:0190aa00-0000-7000-8000-0000000000a1",
        role: "viewer",
        expires_at: null,
      },
    ]);

    const dialog = await openShare();

    expect(await within(dialog).findByText("Can view")).not.toBeNull();
    expect(
      within(dialog).queryByRole("combobox", { name: /Access/ }),
    ).toBeNull();
    expect(within(dialog).queryByText(/view and add/)).toBeNull();
    expect(
      within(dialog).getByText(
        "People you share with can look at the photos and videos. They cannot add, change or remove any.",
      ),
    ).not.toBeNull();
  });

  /**
   * Two albums on the list, the first opened and about to be shared. `list` and `detail` answer the
   * nth read of the list and of an album first, `shares` the nth read of the first album's shares.
   */
  const sharing = async (
    answers: {
      list?: (n: number) => Promise<Response> | undefined;
      detail?: (n: number) => Promise<Response> | undefined;
      shares?: (n: number) => Promise<Response> | undefined;
      /** Waited for before the server shares the album; a cancelled request does not share it. */
      grant?: Promise<Response>;
    } = {},
  ) => {
    const state = {
      shared: false,
      lists: 0,
      details: [] as string[],
      shares: 0,
      grants: 0,
    };
    const app = open("/albums", {
      albums: (_url, n) => {
        state.lists = n;
        return (
          answers.list?.(n) ??
          pageOf([album(1, { shared: state.shared }), album(2)])
        );
      },
      detail: (url, n) => {
        const second = url.pathname.endsWith("2");
        state.details.push(second ? "second" : "first");
        return answers.detail?.(n) ?? json(detailOf(second ? 2 : 1));
      },
      other: (url, init) => {
        if (url.pathname === "/api/v1/authz/check")
          return json({ allowed: true });
        if (url.pathname === "/api/v1/shares" && init?.method === "POST") {
          state.grants += 1;
          const done = (): Response => {
            state.shared = true;
            return json({}, { status: 201 });
          };
          if (!answers.grant) return done();
          return new Promise((resolve, reject) => {
            void answers.grant?.then(() => {
              resolve(done());
            });
            init.signal?.addEventListener("abort", () => {
              reject(new DOMException("Aborted", "AbortError"));
            });
          });
        }
        if (url.pathname === "/api/v1/shares") {
          state.shares += 1;
          return (
            answers.shares?.(state.shares) ??
            json({ items: [], next_cursor: null })
          );
        }
        if (url.pathname === "/api/v1/household/members")
          return json({
            items: [
              {
                id: "stube:core:account:0190aa00-0000-7000-8000-0000000000a1",
                display_name: "Sam",
                role: "member",
              },
            ],
            next_cursor: null,
          });
        return undefined;
      },
    });
    await fireEvent.click(
      await screen.findByRole("button", { name: /Album 1/ }),
    );
    return { ...app, state };
  };
  const shareIt = async () => {
    const dialog = await openShare();
    await fireEvent.click(
      await within(dialog).findByRole("button", { name: "Share" }),
    );
    return dialog;
  };
  const toList = async () => {
    await fireEvent.click(
      screen.getByRole("button", { name: "Back to Albums" }),
    );
    await screen.findByRole("heading", { level: 1, name: "Albums" });
  };

  it("a_share_that_finishes_after_another_album_was_opened_is_the_first_albums", async () => {
    const reload = held();
    const { ctx, state } = await sharing({
      shares: (n) => (n === 2 ? reload.promise : undefined),
    });
    await shareIt();
    await waitFor(() => {
      expect(state.shares).toBe(2);
    });
    ctx.navigate(albumPath(album(2).id));
    await screen.findByRole("heading", { level: 1, name: "Album 2" });
    const reads = state.details.length;

    reload.resolve(json({ items: [], next_cursor: null }));
    await settle();

    // The album on screen has nothing to do with it.
    expect(state.details).toHaveLength(reads);
    await toList();
    expect(await screen.findByText("1 item · Shared")).not.toBeNull();
  });

  it("a_share_still_on_its_way_when_the_album_is_left_shows_on_the_card", async () => {
    const grant = held();
    const { state } = await sharing({ grant: grant.promise });
    await shareIt();
    await waitFor(() => {
      expect(state.grants).toBe(1);
    });
    await toList();
    expect(screen.queryByText("1 item · Shared")).toBeNull();

    grant.resolve(json({}));

    expect(await screen.findByText("1 item · Shared")).not.toBeNull();
  });

  it("the_card_says_shared_also_when_the_album_itself_answers_during_the_read", async () => {
    const list = held();
    const detail = held();
    const { state } = await sharing({
      list: (n) => (n === 2 ? list.promise : undefined),
      // The album is read when it is opened, when its share screen is, and after the share.
      detail: (n) => (n === 3 ? detail.promise : undefined),
    });
    await shareIt();
    await waitFor(() => {
      expect(state.details).toHaveLength(3);
    });
    await toList();
    await waitFor(() => {
      expect(state.lists).toBe(2);
    });

    detail.resolve(json(detailOf(1, { revision: 2 })));
    await settle();
    list.resolve(pageOf([album(1, { shared: true }), album(2)]));

    expect(await screen.findByText("1 item · Shared")).not.toBeNull();
    expect(state.lists).toBe(2);
  });

  it("a_read_sent_before_the_last_share_change_does_not_decide_the_card", async () => {
    const list = held();
    const { state } = await sharing({
      list: (n) => (n === 2 ? list.promise : undefined),
    });
    await shareIt();
    await waitFor(() => {
      expect(state.details).toHaveLength(3);
    });
    await toList();
    await waitFor(() => {
      expect(state.lists).toBe(2);
    });
    // Shared again while that read is out: what it brings is the album as it was before.
    await fireEvent.click(screen.getByRole("button", { name: /Album 1/ }));
    await shareIt();
    await waitFor(() => {
      expect(state.details).toHaveLength(6);
    });
    await toList();

    list.resolve(pageOf([album(1, { shared: false }), album(2)]));

    expect(await screen.findByText("1 item · Shared")).not.toBeNull();
    expect(state.lists).toBe(3);
  });

  it("a_viewer_is_not_offered_to_share", async () => {
    server({
      role: "viewer",
      owner: "stube:core:account:0190aa00-0000-7000-8000-0000000000a1",
    });

    await offersAction("Leave album");

    expect(screen.queryByRole("button", { name: "Share" })).toBeNull();
  });

  it("share_stays_unreachable_until_sharing_is_switched_on", async () => {
    features.sharing = false;
    server();

    await offersAction("Edit album");

    expect(screen.queryByRole("button", { name: "Share" })).toBeNull();
  });
});
