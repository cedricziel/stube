import { describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { removeSummary } from "../src/album-photo-text.ts";
import { albumPhotosDeFormal } from "../src/texts/album-photos-de.ts";
import { de } from "../src/texts/de.ts";
import { album, asset, detailOf, json, open, photo } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

polyfillDialog();
Object.assign(HTMLElement.prototype, {
  showPopover: () => undefined,
  hidePopover: () => undefined,
});

const assets = () => json({ items: [photo(1), photo(2)], next_cursor: null });
const show = (texts = de, items = assets) =>
  open(albumPath(album(1).id), {
    texts,
    detail: () => json(detailOf(1)),
    assets: items,
  });

describe("The photos of an album in German", () => {
  it("names_the_grid_and_how_to_select", async () => {
    show();

    expect(
      await screen.findByRole("listbox", { name: "Fotos in diesem Album" }),
    ).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Auswählen" }));
    await fireEvent.click(screen.getAllByRole("option")[0] as Element);

    const bar = within(await screen.findByRole("toolbar", { name: "Auswahl" }));
    expect(
      bar.getByRole("button", { name: "Aus Album entfernen" }),
    ).toBeTruthy();
  });

  it("offers_a_photos_menu", async () => {
    show();
    await screen.findByRole("listbox", { name: "Fotos in diesem Album" });

    await fireEvent.contextMenu(screen.getAllByRole("option")[0] as Element);

    // Looked up by attribute: jsdom knows nothing of popovers, so a query by role misses it.
    const offered = () =>
      [...document.querySelectorAll('[role="menu"] [role="menuitem"]')].map(
        (item) => item.textContent.trim().replace(/\s+/g, " "),
      );
    await waitFor(() => {
      expect(offered()).toContain("Als Albumcover verwenden");
    });
    for (const label of [
      "Öffnen Enter",
      "Auswählen",
      "Zu Album hinzufügen",
      "Zu Favoriten F",
      "In Dateien öffnen",
      "Aus Album entfernen",
    ])
      expect(offered()).toContain(label);
  });

  it("says_that_an_album_has_no_photos", async () => {
    show(de, () => json({ items: [], next_cursor: null }));

    expect(await screen.findByText("Keine Fotos in diesem Album")).toBeTruthy();
    expect(
      screen.getByText(
        "Hier erscheinen Fotos, die zu diesem Album hinzugefügt werden.",
      ),
    ).toBeTruthy();
  });

  it("says_what_removing_a_selection_did", () => {
    const result = {
      removed: [asset(1), asset(2)],
      skipped: [{ id: asset(3), reason: "not_found" }],
    };

    expect(removeSummary(result as never, 0, true, albumPhotosDeFormal)).toBe(
      "2 Fotos aus dem Album entfernt. 1 Foto war nicht mehr darin. Die Fotos bleiben in Ihrer Mediathek.",
    );
  });
});
