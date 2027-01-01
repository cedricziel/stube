import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { beforeAll, describe, expect, it } from "vitest";
import { bulkSummary, bulkFailure } from "../src/bulk.ts";
import { comingText } from "../src/download.ts";
import { menuLabel } from "../src/item-actions.ts";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import { assetLabel, type TimelineAsset } from "../src/timeline.ts";
import { open } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

beforeAll(polyfillDialog);

describe("The timeline in German", () => {
  it("opens_the_timeline_in_german", async () => {
    open("/", { texts: de });

    const grid = await screen.findByRole("listbox", {
      name: "Fotos nach Datum",
    });
    expect(
      await within(grid).findByRole("group", { name: "Juli 2026 (1 Objekt)" }),
    ).toBeTruthy();
    expect(
      await within(grid).findByRole("option", {
        name: /^Foto vom 12\. Juli 2026 um 10:00/,
      }),
    ).toBeTruthy();
    expect(screen.getByRole("main", { name: "Fotos" })).toBeTruthy();
    expect(
      screen.getByRole("heading", { level: 1, name: "Mediathek" }),
    ).toBeTruthy();
    const places = within(
      screen.getByRole("navigation", { name: "Bereiche in Fotos" }),
    );
    expect(
      places
        .getByRole("button", { name: "Mediathek" })
        .getAttribute("aria-current"),
    ).toBe("page");
    for (const name of ["Alle", "Videos"])
      expect(screen.getByRole("radio", { name })).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "Zu den Fotos springen" }),
    ).toBeTruthy();
  });

  it("selects_in_german", async () => {
    open("/", { texts: de });
    const photo = await screen.findByRole("option", { name: /^Foto vom/ });

    await fireEvent.click(screen.getByRole("button", { name: "Auswählen" }));
    await fireEvent.click(photo);

    const bar = within(screen.getByRole("toolbar", { name: "Auswahl" }));
    expect(bar.getByText("1 ausgewählt")).toBeTruthy();
    expect(bar.getByRole("button", { name: "Auswahl beenden" })).toBeTruthy();
    expect(
      bar.getByRole("button", { name: "Zu Album hinzufügen" }),
    ).toBeTruthy();
    expect(bar.getByRole("button", { name: "Zu Favoriten" })).toBeTruthy();
    expect(
      bar.getByRole("button", { name: "Juli 2026 auswählen" }),
    ).toBeTruthy();
    expect(
      await bar.findByRole("button", { name: "Herunterladen" }),
    ).toBeTruthy();
  });

  it("says_in_german_that_the_timeline_did_not_load", async () => {
    open("/", {
      texts: de,
      timeline: () => new Response("no", { status: 502 }),
    });

    expect((await screen.findByRole("alert")).textContent).toContain(
      "Die Mediathek konnte nicht geladen werden",
    );
  });

  it("keeps_the_noun_in_the_name_of_a_tile_without_a_preview", async () => {
    open("/", { texts: de });
    const tile = await screen.findByRole("option", { name: /^Foto vom/ });

    await fireEvent.error(within(tile).getByRole("img"));

    await waitFor(() => {
      expect(tile.getAttribute("aria-label")).toMatch(/, keine Vorschau$/);
    });
  });

  it("says_what_was_done_and_what_is_coming", () => {
    expect(bulkSummary("favourite", true, 2, 0, de)).toBe(
      "2 Fotos als Favorit markiert",
    );
    expect(bulkSummary("archived", false, 1, 1, de)).toBe(
      "1 Foto aus dem Archiv geholt; 1 ist nicht mehr verfügbar",
    );
    expect(bulkFailure("archived", true, de)).toBe(
      "Die Fotos konnten nicht archiviert werden",
    );
    expect(menuLabel(0, de)).toBe("Aktionen für das Foto");
    expect(menuLabel(3, de)).toBe("Aktionen für 3 Fotos");
    expect(comingText(3, 1_800_000, "de", de)).toBe(
      "3 Objekte, etwa 1,8\u00a0MB",
    );
    expect(de.download.starting(comingText(1, 1_800_000, "de", de))).toBe(
      "Wird heruntergeladen: 1 Objekt, etwa 1,8\u00a0MB.",
    );
    expect(de.download.starting(comingText(2, 5_000_000, "de", de))).toBe(
      "Wird heruntergeladen: 2 Objekte, etwa 5\u00a0MB.",
    );
    expect(deFormal.download.notStarted).not.toBe(de.download.notStarted);
    const filed = {
      kind: "video",
      no_capture_date: true,
      taken_local: "2026-07-12 10:00:00",
    } as TimelineAsset;
    expect(assetLabel(filed, "de", de)).toBe("Video, Datei vom 12. Juli 2026");
  });
});
