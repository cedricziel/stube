import { afterEach, beforeAll, beforeEach, describe, expect, it } from "vitest";
import { fireEvent, screen, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { features } from "../src/features.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { A } from "./album-remove-helpers.ts";
import { detailOf, json, open } from "./albums-helpers.ts";

beforeAll(polyfillDialog);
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

const share = async () => {
  await fireEvent.click(await screen.findByRole("button", { name: "Share" }));
  return screen.findByRole("dialog", { name: /Share “Album 1”/ });
};

describe("The share screen of an album", () => {
  it("share_screen_says_how_many_photos_are_not_shown", async () => {
    server({ not_shown_to_others: 3 });

    const dialog = await share();

    expect(
      await within(dialog).findByText("3 photos in this album are not shown to others."),
    ).not.toBeNull();
    expect(
      within(dialog).getByText("Others see a photo only while you may edit its file."),
    ).not.toBeNull();
  });

  it("one_photo_is_said_in_the_singular", async () => {
    server({ not_shown_to_others: 1 });

    const dialog = await share();

    expect(
      await within(dialog).findByText("1 photo in this album is not shown to others."),
    ).not.toBeNull();
  });

  it("when_others_see_every_photo_nothing_is_counted", async () => {
    server({ not_shown_to_others: 0 });

    const dialog = await share();
    await within(dialog).findByRole("button", { name: "Share" });

    expect(within(dialog).queryByText(/not shown to others/)).toBeNull();
  });

  it("it_offers_everyone_in_the_household_with_the_note_on_later_members_and_no_links", async () => {
    server({ not_shown_to_others: 0 });

    const dialog = await share();

    expect(
      await within(dialog).findByText(
        "“Everyone in the household” includes people who join the household later.",
      ),
    ).not.toBeNull();
    expect(within(dialog).queryByRole("button", { name: "Create link" })).toBeNull();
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
