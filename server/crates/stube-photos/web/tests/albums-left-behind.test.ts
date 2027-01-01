import { describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { album, json, open, pageOf } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

polyfillDialog();

const SAM = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";
const GONE = "stube:core:account:0190aa00-0000-7000-8000-0000000000a2";
const UUID = "0190aa00-0000-7000-8000-0000000000b1";
const LIST = "/api/photos/v1/albums/left-behind";
const FORMER = "/api/v1/household/former-members";

const left = (n: number, extra: Record<string, unknown> = {}) => ({
  id: `stube:photos:album:0190aa00-0000-7000-8000-0000000000b${String(n)}`,
  title: `Trip ${String(n)}`,
  left_by: SAM,
  everyone_in_household: false,
  people: 2,
  ...extra,
});

interface Sent {
  readonly path: string;
  readonly key: string | null;
}

function household(
  role: string,
  options: { remove?: () => Response; names?: boolean } = {},
) {
  const removed: Sent[] = [];
  const albums = [
    left(1),
    left(2, { left_by: GONE, everyone_in_household: true, people: null }),
  ];
  const app = open("/albums", {
    session: { kind: "user", role },
    albums: () => pageOf([album(1)]),
    other: (url, init) => {
      if (url.pathname === LIST) return pageOf(albums);
      if (url.pathname === FORMER)
        return options.names === false
          ? new Response(null, { status: 500 })
          : json({
              items: [{ id: SAM, display_name: "Sam" }],
              next_cursor: null,
            });
      if (url.pathname.startsWith(`${LIST}/`) && init?.method === "DELETE") {
        removed.push({
          path: url.pathname,
          key: new Headers(init.headers).get("idempotency-key"),
        });
        return options.remove?.() ?? new Response(null, { status: 204 });
      }
      return undefined;
    },
  });
  return { app, removed };
}

const entry = () =>
  screen.findByRole("button", { name: "Albums left behind (2)" });
const row = (title: string) =>
  screen.getByText(title).closest("li") as HTMLElement;

async function ask(title: string) {
  await fireEvent.click(await entry());
  await screen.findByText(title);
  await fireEvent.click(
    screen.getByRole("button", { name: `Delete: ${title}` }),
  );
  return screen.findByRole("dialog", { name: "Delete album" });
}

describe("Albums left behind", () => {
  it("a_household_owner_sees_the_albums_left_behind", async () => {
    household("owner");

    await fireEvent.click(await entry());

    await waitFor(() => {
      expect(row("Trip 1").textContent).toContain("Sam · 2 people see it");
    });
    expect(row("Trip 2").textContent).toContain(
      "Someone who left · Everyone in the household sees it",
    );
    expect(document.activeElement).toBe(
      screen.getByRole("heading", { name: "Albums left behind" }),
    );
    expect(document.querySelector("img")).toBeNull();
    // The page replaces the list of albums, it does not sit above it.
    expect(screen.queryByRole("button", { name: /Album 1/ })).toBeNull();
    expect(screen.queryByRole("group", { name: "Albums to show" })).toBeNull();
  });

  it("nobody_else_is_asked_for_or_shown_them", async () => {
    const { app } = household("admin");
    await screen.findByRole("button", { name: /Album 1/ });

    expect(
      screen.queryByRole("button", { name: /Albums left behind/ }),
    ).toBeNull();
    expect(app.requests.some((request) => request.startsWith(LIST))).toBe(
      false,
    );
  });

  it("delete_asks_first_and_says_what_stays", async () => {
    const { removed } = household("owner");
    const dialog = await ask("Trip 1");

    expect(dialog.textContent).toContain(
      "Delete “Trip 1”? The album is deleted for everyone who can see it. " +
        "No photo is deleted: the photos stay with their owners.",
    );
    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Cancel" }),
    );

    expect(removed).toEqual([]);
    expect(screen.getByText("Trip 1")).not.toBeNull();
  });

  it("delete_ends_one_album", async () => {
    const { app, removed } = household("owner");
    const dialog = await ask("Trip 1");

    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Delete album" }),
    );

    await waitFor(() => {
      expect(screen.queryByText("Trip 1")).toBeNull();
    });
    expect(removed.map((sent) => sent.path)).toEqual([`${LIST}/${UUID}`]);
    expect(removed[0]?.key).toMatch(/^".+"$/);
    expect(screen.getByText("Trip 2")).not.toBeNull();
    expect(app.element.textContent).toContain("“Trip 1” is deleted.");
    await fireEvent.click(
      screen.getByRole("button", { name: "Back to Albums" }),
    );
    expect(
      await screen.findByRole("button", { name: "Albums left behind (1)" }),
    ).not.toBeNull();
  });

  it("an_album_that_is_already_gone_leaves_the_list", async () => {
    household("owner", {
      remove: () =>
        new Response(
          JSON.stringify({
            type: "urn:stube:problem:not-found",
            title: "Not found",
          }),
          {
            status: 404,
            headers: { "content-type": "application/problem+json" },
          },
        ),
    });
    const dialog = await ask("Trip 1");

    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Delete album" }),
    );

    await waitFor(() => {
      expect(screen.queryByText("Trip 1")).toBeNull();
    });
  });

  it("a_refused_delete_says_so_and_keeps_the_album", async () => {
    household("owner", {
      remove: () =>
        new Response(
          JSON.stringify({
            type: "urn:stube:problem:forbidden",
            title: "Not allowed",
          }),
          {
            status: 403,
            headers: { "content-type": "application/problem+json" },
          },
        ),
    });
    const dialog = await ask("Trip 1");

    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Delete album" }),
    );

    await waitFor(() => {
      expect(within(dialog).getByRole("alert").textContent).toContain(
        "Not allowed",
      );
    });
    expect(screen.getByText("Trip 1")).not.toBeNull();
  });

  it("without_names_each_is_someone_who_left", async () => {
    household("owner", { names: false });

    await fireEvent.click(await entry());

    await screen.findByText("Trip 1");
    expect(row("Trip 1").textContent).toContain("Someone who left");
  });
});
