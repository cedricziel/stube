import { describe, expect, it } from "vitest";
import { fireEvent, screen, within } from "@testing-library/svelte";
import { audienceNote } from "../src/add-text.ts";
import { addOutcome, addSummary, albumPath } from "../src/albums.ts";
import { addAlbumDe, addAlbumDeFormal } from "../src/texts/add-de.ts";
import { de } from "../src/texts/de.ts";
import { album, detailOf, json, open, pageOf } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

polyfillDialog();
Object.assign(HTMLElement.prototype, {
  showPopover: () => undefined,
  hidePopover: () => undefined,
});

const SAM = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";

describe("Adding to an album in German", () => {
  it("names_the_dialog_for_adding_photos", async () => {
    open(albumPath(album(1).id), {
      texts: de,
      detail: () =>
        json(detailOf(1, { audience: { accounts: [], everyone: false } })),
    });

    await fireEvent.click(
      await screen.findByRole("button", { name: "Fotos hinzufügen" }),
    );

    const dialog = within(
      await screen.findByRole("dialog", {
        name: "Fotos zu „Album 1“ hinzufügen",
      }),
    );
    expect(
      await dialog.findByRole("listbox", { name: "Deine Fotos" }),
    ).toBeTruthy();
    expect(dialog.getByText("0 ausgewählt")).toBeTruthy();
    expect(dialog.getByRole("button", { name: "Hinzufügen" })).toBeTruthy();
    expect(dialog.getByRole("button", { name: "Abbrechen" })).toBeTruthy();
  });

  it("offers_the_assistants_suggestion_and_says_that_there_is_none", async () => {
    open("/albums", { texts: de, albums: () => pageOf([album(1)]) });

    await fireEvent.click(
      await screen.findByRole("button", {
        name: "Vorschläge des Assistenten prüfen",
      }),
    );

    const dialog = within(
      await screen.findByRole("dialog", { name: "Album prüfen" }),
    );
    expect(
      await dialog.findByText(/^Vorschlag nicht verfügbar\./),
    ).toBeTruthy();
    expect(dialog.getByRole("button", { name: "Schließen" })).toBeTruthy();
  });

  it("says_who_will_see_the_photos_in_the_words_of_the_phone", () => {
    const names = new Map([[SAM, "Sam"]]);
    const to = (accounts: string[], everyone = false) => ({
      accounts,
      everyone,
    });

    expect(
      audienceNote(
        to([]),
        { role: "owner", owner: "me" },
        names,
        "me",
        addAlbumDe,
      ),
    ).toBe("Außer dir kann gerade niemand dieses Album sehen.");
    expect(
      audienceNote(
        to([SAM]),
        { role: "owner", owner: "me" },
        names,
        "me",
        addAlbumDe,
      ),
    ).toBe(
      "Sam kann dieses Album sehen. Wer das Album sieht, kann die Originale herunterladen. Darin steht, wo die Fotos aufgenommen wurden.",
    );
    expect(
      audienceNote(
        to([], true),
        { role: "contributor", owner: SAM },
        names,
        "me",
        addAlbumDeFormal,
      ),
    ).toBe(
      "Alle im Haushalt können dieses Album sehen. Sam kann es später mit weiteren Personen teilen. Wer das Album sieht, kann die Originale herunterladen. Darin steht, wo die Fotos aufgenommen wurden.",
    );
  });

  it("says_what_an_add_did", () => {
    const result = {
      added: ["a", "b"],
      skipped: [{ id: "c", reason: "already-present" }],
    };

    expect(addSummary(result as never, de)).toBe(
      "2 Fotos hinzugefügt. 1 Foto war schon im Album.",
    );
    expect(addOutcome(new Error("offline"), de).message).toBe(
      "Die Fotos konnten nicht hinzugefügt werden.",
    );
  });
});
