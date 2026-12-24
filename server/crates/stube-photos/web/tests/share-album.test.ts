import { afterEach, beforeAll, beforeEach, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { features } from "../src/features.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { A } from "./album-remove-helpers.ts";
import { album, detailOf, json, open, pageOf } from "./albums-helpers.ts";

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
      if (url.pathname === "/api/v1/authz/check") return json({ allowed: true });
      if (url.pathname === "/api/v1/shares" && url.searchParams.get("object") === A)
        return json({ items: shares, next_cursor: null });
      if (url.pathname === "/api/v1/household/members")
        return json({
          items: [{ id: "stube:core:account:0190aa00-0000-7000-8000-0000000000a1", display_name: "Sam", role: "member" }],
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

  it("when_others_see_every_photo_it_says_so", async () => {
    server({ not_shown_to_others: 0 });

    const dialog = await openShare();

    expect(await within(dialog).findByText("Others see every photo in this album.")).not.toBeNull();
    expect(within(dialog).queryByText(/not shown to others/)).toBeNull();
  });

  it("before_the_first_share_nothing_is_counted", async () => {
    server({});

    const dialog = await openShare();
    await within(dialog).findByRole("button", { name: "Share" });

    expect(within(dialog).queryByText(/not shown to others|see every photo/)).toBeNull();
  });

  it("it_offers_everyone_in_the_household_with_the_note_on_later_members_and_no_links", async () => {
    server({ not_shown_to_others: 0 });

    const dialog = await openShare();

    expect(
      await within(dialog).findByText(
        "“Everyone in the household” also includes people who join later. Guests cannot see it.",
      ),
    ).not.toBeNull();
    expect(within(dialog).queryByRole("button", { name: "Create link" })).toBeNull();
  });

  it("the_count_is_read_again_after_a_share", async () => {
    const SAM = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";
    let shared = false;
    open(albumPath(A), {
      detail: () => json(detailOf(1, shared ? { not_shown_to_others: 2 } : {})),
      other: (url, init) => {
        if (url.pathname === "/api/v1/authz/check") return json({ allowed: true });
        if (url.pathname === "/api/v1/shares" && init?.method === "POST") {
          shared = true;
          return json({}, { status: 201 });
        }
        if (url.pathname === "/api/v1/shares")
          return json({ items: [], next_cursor: null });
        if (url.pathname === "/api/v1/household/members")
          return json({ items: [{ id: SAM, display_name: "Sam", role: "member" }], next_cursor: null });
        return undefined;
      },
    });

    const dialog = await openShare();
    await within(dialog).findByRole("button", { name: "Share" });
    await fireEvent.click(await within(dialog).findByRole("button", { name: "Share" }));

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
        if (url.pathname === "/api/v1/authz/check") return json({ allowed: true });
        if (url.pathname === "/api/v1/shares" && init?.method === "POST") {
          shared = true;
          return json({}, { status: 201 });
        }
        if (url.pathname === "/api/v1/shares") return json({ items: [], next_cursor: null });
        if (url.pathname === "/api/v1/household/members")
          return json({
            items: [{ id: "stube:core:account:0190aa00-0000-7000-8000-0000000000a1", display_name: "Sam", role: "member" }],
            next_cursor: null,
          });
        return undefined;
      },
    });
    await fireEvent.click(await screen.findByRole("button", { name: /Album 1/ }));

    const dialog = await openShare();
    await fireEvent.click(await within(dialog).findByRole("button", { name: "Share" }));
    await waitFor(() => {
      expect(shared).toBe(true);
    });
    await fireEvent.click(within(dialog).getByRole("button", { name: "Done" }));
    await fireEvent.click(screen.getByRole("button", { name: "Back to Albums" }));

    expect(await screen.findByText("1 item · Shared")).not.toBeNull();
  });

  it("offers_view_and_add", async () => {
    server({ audience: { everyone: false, accounts: [] } });

    const dialog = await openShare();
    const access = await within(dialog).findByRole("combobox", { name: "Access" });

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
    expect(within(dialog).queryByRole("combobox", { name: /Access/ })).toBeNull();
    expect(within(dialog).queryByText(/view and add/)).toBeNull();
    expect(
      within(dialog).getByText(
        "People you share with can look at the photos and videos. They cannot add, change or remove any.",
      ),
    ).not.toBeNull();
  });

  it("a_viewer_is_not_offered_to_share", async () => {
    server({ role: "viewer", owner: "stube:core:account:0190aa00-0000-7000-8000-0000000000a1" });

    await screen.findByRole("button", { name: "Leave album" });

    expect(screen.queryByRole("button", { name: "Share" })).toBeNull();
  });

  it("share_stays_unreachable_until_sharing_is_switched_on", async () => {
    features.sharing = false;
    server();

    await screen.findByRole("button", { name: "Edit album" });

    expect(screen.queryByRole("button", { name: "Share" })).toBeNull();
  });
});
