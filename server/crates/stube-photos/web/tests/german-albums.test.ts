import { describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import { album, json, open, pageOf } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

polyfillDialog();
// jsdom has no popovers; the menu only has to be in the page.
Object.assign(HTMLElement.prototype, {
  showPopover: () => undefined,
  hidePopover: () => undefined,
});

const SAM = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";
const LIST = "/api/photos/v1/albums/left-behind";

// One page more, then the end: the count reads every page.
const own = (url: URL) =>
  url.searchParams.has("cursor")
    ? pageOf([])
    : pageOf([album(1), album(2, { shared: true })], "next");

describe("The list of albums in German", () => {
  it("names_the_lists_and_what_each_album_holds", async () => {
    open("/albums", { texts: de, albums: own });

    expect(await screen.findByText("1 Objekt")).toBeTruthy();
    expect(screen.getByText("2 Objekte · Geteilt")).toBeTruthy();
    const lists = within(screen.getByRole("group", { name: "Welche Alben" }));
    for (const name of ["Meine Alben", "Mit mir geteilt", "Geteilte Links"])
      expect(
        lists.getByRole("button", { name: new RegExp(`^${name}`) }),
      ).toBeTruthy();
    expect(
      screen.getByRole("heading", { name: "Alben", level: 1 }),
    ).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "Weitere Alben laden" }),
    ).toBeTruthy();
  });

  it("marks_what_is_new_on_a_tile", async () => {
    open("/albums", {
      texts: de,
      albums: () =>
        pageOf([album(1, { never_opened: true }), album(2, { new_count: 3 })]),
    });

    expect(await screen.findByText("Neu")).toBeTruthy();
    expect(screen.getByText("3 neu")).toBeTruthy();
  });

  it("says_that_there_are_none_yet_in_the_words_of_the_phone", async () => {
    open("/albums", { texts: deFormal });

    expect(await screen.findByText("Noch keine Alben")).toBeTruthy();
    expect(
      screen.getByText("Hier erscheinen Ihre eigenen Alben."),
    ).toBeTruthy();
  });

  it("says_who_shares_an_album", async () => {
    open("/albums", {
      texts: de,
      albums: (url) =>
        url.searchParams.get("filter") === "shared"
          ? pageOf([album(3, { role: "viewer", owner: SAM })])
          : pageOf([]),
      other: (url) =>
        url.pathname === "/api/v1/household/members"
          ? json({
              items: [{ id: SAM, display_name: "Sam" }],
              next_cursor: null,
            })
          : undefined,
    });

    expect(await screen.findByText("Geteilt von Sam · 3 Objekte")).toBeTruthy();
  });

  it("offers_an_albums_menu", async () => {
    open("/albums", { texts: de, albums: own });

    await fireEvent.contextMenu(await screen.findByText("Album 1"));

    // Looked up by attribute: jsdom knows nothing of popovers, so a query by role misses it.
    const offered = () =>
      [
        ...document.querySelectorAll(
          '[role="menu"][aria-label="Aktionen für „Album 1“"] [role="menuitem"]',
        ),
      ].map((item) => item.textContent.trim().replace(/\s+/g, " "));
    await waitFor(() => {
      expect(offered()).toEqual([
        "Öffnen Enter",
        "Fotos hinzufügen",
        "Album bearbeiten",
        "Album teilen",
        "Album herunterladen",
      ]);
    });
  });

  it("creates_an_album", async () => {
    open("/albums", { texts: de, albums: own });
    await screen.findByText("1 Objekt");

    const list = within(screen.getByRole("region", { name: "Alben" }));
    await fireEvent.click(list.getByRole("button", { name: "Neues Album" }));
    const dialog = within(
      await screen.findByRole("dialog", { name: "Neues Album" }),
    );
    expect(
      dialog.getByRole("textbox", { name: /Name des Albums/ }),
    ).toBeTruthy();
    expect(dialog.getByRole("textbox", { name: "Beschreibung" })).toBeTruthy();
    expect(dialog.getByRole("button", { name: "Abbrechen" })).toBeTruthy();
    await fireEvent.click(dialog.getByRole("button", { name: "Erstellen" }));

    expect(
      await dialog.findByText("Der Name braucht 1 bis 200 Zeichen."),
    ).toBeTruthy();
  });

  it("lets_a_household_owner_delete_an_album_left_behind", async () => {
    open("/albums", {
      texts: de,
      session: { kind: "user", role: "owner" },
      albums: own,
      other: (url, init) => {
        if (url.pathname === LIST)
          return pageOf([
            {
              id: album(9).id,
              title: "Reise",
              left_by: SAM,
              everyone_in_household: false,
              people: 2,
            },
          ]);
        if (url.pathname.startsWith(`${LIST}/`) && init?.method === "DELETE")
          return new Response(null, { status: 204 });
        return undefined;
      },
    });

    await fireEvent.click(
      await screen.findByRole("button", { name: "Zurückgelassene Alben (1)" }),
    );
    expect(
      await screen.findByText(
        "Jemand, der nicht mehr dabei ist · 2 Personen sehen es",
      ),
    ).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "Zurück zu den Alben" }),
    ).toBeTruthy();
    await fireEvent.click(
      screen.getByRole("button", { name: "„Reise“ löschen" }),
    );
    const dialog = within(
      await screen.findByRole("dialog", { name: "Album löschen" }),
    );
    expect(
      dialog.getByText(
        "„Reise“ löschen? Danach sieht es niemand mehr. Fotos werden dabei nicht gelöscht.",
      ),
    ).toBeTruthy();
    await fireEvent.click(dialog.getByRole("button", { name: "Löschen" }));

    expect(await screen.findByText("„Reise“ ist gelöscht.")).toBeTruthy();
    expect(screen.getByText("Keine zurückgelassenen Alben")).toBeTruthy();
  });
});
