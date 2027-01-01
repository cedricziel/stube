import { describe, expect, it } from "vitest";
import { fireEvent, screen, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import {
  album,
  detailOf,
  json,
  open,
  pageOf,
  photo,
} from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

polyfillDialog();
Object.assign(HTMLElement.prototype, {
  showPopover: () => undefined,
  hidePopover: () => undefined,
});

const SAM = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";
const totals = {
  photos: 2,
  videos: 1,
  new: 3,
  never_opened: false,
  first_taken: "2026-07-12",
  last_taken: "2026-07-14",
};
const assets = () => json({ items: [photo(1)], next_cursor: null, totals });
const members = (url: URL) =>
  url.pathname === "/api/v1/household/members"
    ? json({ items: [{ id: SAM, display_name: "Sam" }], next_cursor: null })
    : undefined;

describe("One album in German", () => {
  it("says_what_the_album_holds", async () => {
    open(albumPath(album(1).id), {
      texts: de,
      detail: () => json(detailOf(1)),
      assets,
      other: members,
    });

    const page = within(await screen.findByRole("region", { name: "Album" }));
    expect(await page.findByText(/1 Foto · 3 neu$/)).toBeTruthy();
    expect(
      page.getByRole("button", { name: "Zurück zu den Alben" }),
    ).toBeTruthy();
    expect(page.getByRole("button", { name: "Album bearbeiten" })).toBeTruthy();
  });

  it("edits_an_album", async () => {
    open(albumPath(album(1).id), {
      texts: de,
      detail: () => json(detailOf(1)),
      assets,
    });

    await fireEvent.click(
      await screen.findByRole("button", { name: "Album bearbeiten" }),
    );
    const dialog = within(
      await screen.findByRole("dialog", { name: "Album bearbeiten" }),
    );
    expect(
      dialog.getByRole("textbox", { name: /Name des Albums/ }),
    ).toBeTruthy();
    expect(dialog.getByRole("textbox", { name: "Beschreibung" })).toBeTruthy();
    expect(dialog.getByText("Reihenfolge der Fotos")).toBeTruthy();
    expect(dialog.getByText("Neueste Fotos zuerst")).toBeTruthy();
    expect(dialog.getByRole("button", { name: "Speichern" })).toBeTruthy();
    expect(dialog.getByRole("button", { name: "Abbrechen" })).toBeTruthy();
  });

  it("shares_an_album", async () => {
    open(albumPath(album(1).id), {
      texts: deFormal,
      detail: () => json(detailOf(1, { not_shown_to_others: 1 })),
      assets,
      other: (url) =>
        url.pathname.startsWith("/api/v1/") ? pageOf([]) : undefined,
    });

    await fireEvent.click(
      await screen.findByRole("button", { name: "Album teilen" }),
    );
    const dialog = within(
      await screen.findByRole("dialog", { name: "„Album 1“ teilen" }),
    );
    expect(
      dialog.getByText(
        "Personen, mit denen Sie teilen, können die Fotos und Videos ansehen, aber keine hinzufügen, ändern oder entfernen.",
      ),
    ).toBeTruthy();
    expect(
      dialog.getByText(/^1 Foto ist für andere nicht zu sehen\./),
    ).toBeTruthy();
    expect(dialog.getByRole("button", { name: "Fertig" })).toBeTruthy();
  });

  it("asks_before_a_person_leaves_an_album", async () => {
    open(albumPath(album(1).id), {
      texts: de,
      detail: () => json(detailOf(1, { role: "viewer", owner: SAM })),
      assets,
      other: (url) =>
        url.pathname === "/api/v1/shares"
          ? pageOf([
              {
                id: "stube:core:share:0190aa00-0000-7000-8000-0000000000c1",
                object: { id: album(1).id },
                subject:
                  "stube:core:account:0190aa00-0000-7000-8000-0000000000a2",
              },
            ])
          : members(url),
    });

    expect(await screen.findByText("Geteilt von Sam")).toBeTruthy();
    await fireEvent.click(
      screen.getByRole("button", { name: "Album verlassen" }),
    );
    const dialog = within(
      await screen.findByRole("dialog", { name: "Album verlassen" }),
    );
    expect(
      await dialog.findByText(
        "„Album 1“ verlassen? Danach siehst du es nicht mehr.",
      ),
    ).toBeTruthy();
    expect(dialog.getByRole("button", { name: "Verlassen" })).toBeTruthy();
  });

  it("says_that_an_album_is_not_there", async () => {
    open(albumPath(album(7).id), {
      texts: de,
      detail: () => new Response(null, { status: 404 }),
    });

    expect(
      await screen.findByRole("heading", {
        name: "Dieses Album ist nicht verfügbar",
      }),
    ).toBeTruthy();
  });
});
