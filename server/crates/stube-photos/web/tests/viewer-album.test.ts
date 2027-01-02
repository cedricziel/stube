import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { ALBUMS_PATH, albumPath } from "../src/albums.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import {
  album,
  detailOf,
  json,
  open,
  pageOf,
  problem,
} from "./albums-helpers.ts";
import { A, day, label, viewer } from "./album-remove-helpers.ts";
import {
  albumActions,
  chooseAction,
  offersAction,
} from "./album-action-helpers.ts";

beforeAll(polyfillDialog);

const SAM = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";
const BEA = "stube:core:account:0190aa00-0000-7000-8000-0000000000b2";
const EVERYONE = "stube:core:household:0190aa00-0000-7000-8000-0000000000ff";
const OWN_SHARE = "stube:core:share:0190aa00-0000-7000-8000-000000000071";
const HOUSEHOLD_SHARE = "stube:core:share:0190aa00-0000-7000-8000-000000000072";

const share = (id: string, subject: string) => ({
  id,
  object: { id: A, type: "photos/album", title: "Album 1" },
  subject,
  role: "viewer",
});

/** An album Sam shared, as the member `BEA` sees it; `shares` is what names Bea. */
function server(shares: unknown[] = [share(OWN_SHARE, BEA)], owner = SAM) {
  const deleted: string[] = [];
  const left: string[] = [];
  const requests: string[] = [];
  const app = open(albumPath(A), {
    detail: () => json(detailOf(1, { role: "viewer", owner })),
    assets: () => pageOf([day(1), day(2)]),
    albums: () => pageOf([album(2)]),
    other: (url, init) => {
      if (url.pathname === "/api/v1/household/members")
        return json({
          items: [{ id: SAM, display_name: "Sam", role: "member" }],
          next_cursor: null,
        });
      if (
        url.pathname === "/api/v1/shares" &&
        url.searchParams.get("subject") === "me"
      )
        return json({ items: shares, next_cursor: null });
      const method = init?.method;
      if (
        url.pathname.startsWith("/api/v1/shares/") &&
        (method === "DELETE" || method === "POST")
      ) {
        (method === "DELETE" ? deleted : left).push(url.pathname);
        requests.push(`${method} ${url.pathname}`);
        return new Response(null, { status: 204 });
      }
      return undefined;
    },
  });
  return { app, deleted, left, requests };
}

const leave = async () => {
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

describe("A shared album as its viewer sees it", () => {
  it("viewer_has_no_edit_actions", async () => {
    server();
    await screen.findByRole("heading", { level: 1, name: "Album 1" });
    await screen.findByRole("listbox", { name: "Photos in this album" });

    await offersAction("Leave album");
    expect(albumActions()).not.toContain("Edit album");

    const view = await viewer(1, label(1));
    for (const name of [
      "Remove from album",
      "Set as album cover",
      "Favourite",
      "Archive",
      "Add to album",
    ])
      expect(within(view).queryByRole("button", { name })).toBeNull();
  });

  it("it_says_who_shared_the_album", async () => {
    server();

    expect(await screen.findByText("Shared by Sam")).not.toBeNull();
  });

  it("without_the_name_of_the_owner_nothing_is_said_of_who_shared_it", async () => {
    open(albumPath(A), {
      detail: () => json(detailOf(1, { role: "viewer", owner: SAM })),
      other: (url) =>
        url.pathname === "/api/v1/household/members"
          ? problem("No", 500)
          : undefined,
    });
    await screen.findByRole("heading", { level: 1, name: "Album 1" });

    expect(screen.queryByText(/Shared by/)).toBeNull();
  });

  it("an_empty_shared_album_says_the_owner_shares_the_photos", async () => {
    open(albumPath(A), {
      detail: () => json(detailOf(1, { role: "viewer", owner: SAM })),
    });

    expect(
      await screen.findByText("Photos its owner shares will appear here."),
    ).not.toBeNull();
  });

  it("the_owner_s_own_album_still_offers_its_actions_and_no_leave", async () => {
    open(albumPath(A), {
      detail: () => json(detailOf(1)),
      assets: () => pageOf([day(1)]),
    });

    await offersAction("Edit album");
    expect(albumActions()).not.toContain("Leave album");
    expect(screen.queryByText(/Shared by/)).toBeNull();
  });
});

describe("Leaving a shared album", () => {
  it("asks_and_ends_the_member_s_own_share_and_goes_back_to_the_albums", async () => {
    const { app, deleted } = server();
    const dialog = await leave();

    expect(
      within(dialog).getByText("Leave “Album 1”? You will no longer see it."),
    ).not.toBeNull();
    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Leave" }),
    );

    await waitFor(() => {
      expect(deleted).toEqual([`/api/v1/shares/${OWN_SHARE}`]);
    });
    await waitFor(() => {
      expect(app.ctx.calls.navigate).toEqual([
        { path: ALBUMS_PATH, replace: false },
      ]);
    });
  });

  it("cancel_leaves_everything_as_it_was", async () => {
    const { app, deleted } = server();
    const dialog = await leave();

    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Cancel" }),
    );

    expect(deleted).toEqual([]);
    expect(app.ctx.calls.navigate).toEqual([]);
  });

  it("an_album_for_everyone_is_left_like_any_other", async () => {
    const { app, deleted, left } = server([share(HOUSEHOLD_SHARE, EVERYONE)]);
    const dialog = await leave();

    expect(
      within(dialog).getByText("Leave “Album 1”? You will no longer see it."),
    ).not.toBeNull();
    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Leave" }),
    );

    await waitFor(() => {
      expect(app.ctx.calls.navigate).toEqual([
        { path: ALBUMS_PATH, replace: false },
      ]);
    });
    expect(left).toEqual([`/api/v1/shares/${HOUSEHOLD_SHARE}/leave`]);
    expect(deleted).toEqual([]);
  });

  it("the_household_share_is_left_before_the_named_one_is_removed", async () => {
    const { requests } = server([
      share(OWN_SHARE, BEA),
      share(HOUSEHOLD_SHARE, EVERYONE),
    ]);
    const dialog = await leave();

    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Leave" }),
    );

    await waitFor(() => {
      expect(requests).toEqual([
        `POST /api/v1/shares/${HOUSEHOLD_SHARE}/leave`,
        `DELETE /api/v1/shares/${OWN_SHARE}`,
      ]);
    });
  });

  it("an_album_whose_owner_left_says_leaving_cannot_be_undone", async () => {
    server(
      [share(HOUSEHOLD_SHARE, EVERYONE)],
      "stube:core:account:0190aa00-0000-7000-8000-0000000000c3",
    );
    await screen.findByRole("listbox", { name: "Photos in this album" });
    const dialog = await leave();

    expect(
      within(dialog).getByText(
        "Leave “Album 1”? You will no longer see it. Nobody can share it with you again, so this cannot be undone.",
      ),
    ).not.toBeNull();
  });

  it("a_share_that_is_gone_already_counts_as_ended", async () => {
    const app = open(albumPath(A), {
      detail: () => json(detailOf(1, { role: "viewer", owner: SAM })),
      other: (url, init) => {
        if (
          url.pathname === "/api/v1/shares" &&
          url.searchParams.get("subject") === "me"
        )
          return json({ items: [share(OWN_SHARE, BEA)], next_cursor: null });
        if (init?.method === "DELETE")
          return problem("Not found", 404, "urn:stube:problem:not-found");
        return undefined;
      },
    });
    const dialog = await leave();

    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Leave" }),
    );

    await waitFor(() => {
      expect(app.ctx.calls.navigate).toEqual([
        { path: ALBUMS_PATH, replace: false },
      ]);
    });
  });

  it("a_refused_leave_says_so_and_stays", async () => {
    const app = open(albumPath(A), {
      detail: () => json(detailOf(1, { role: "viewer", owner: SAM })),
      other: (url, init) => {
        if (
          url.pathname === "/api/v1/shares" &&
          url.searchParams.get("subject") === "me"
        )
          return json({ items: [share(OWN_SHARE, BEA)], next_cursor: null });
        if (init?.method === "DELETE")
          return problem("Not allowed", 403, "urn:stube:problem:forbidden");
        return undefined;
      },
    });
    const dialog = await leave();

    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Leave" }),
    );

    expect(await within(dialog).findByText("Not allowed")).not.toBeNull();
    expect(app.ctx.calls.navigate).toEqual([]);
  });

  it("an_album_no_share_reaches_the_member_through_has_nothing_to_leave", async () => {
    // A share of another album that names the member is none of this album's.
    const other = {
      ...share(HOUSEHOLD_SHARE, BEA),
      object: { id: album(9).id },
    };
    const { app, deleted } = server([other]);

    await chooseAction("Leave album");

    await waitFor(() => {
      expect(app.ctx.calls.navigate).toEqual([
        { path: ALBUMS_PATH, replace: false },
      ]);
    });
    expect(deleted).toEqual([]);
  });
});
