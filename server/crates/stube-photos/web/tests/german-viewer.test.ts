import { fireEvent, screen, within } from "@testing-library/svelte";
import { beforeAll, describe, expect, it } from "vitest";
import type { AssetDetails } from "../src/asset.ts";
import { detailRows } from "../src/asset-rows.ts";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import { asset, json, open, problem } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

beforeAll(polyfillDialog);

const details = {
  id: asset(1),
  kind: "photo",
  taken_local: "2026-07-12T10:00:00",
  taken_at: "2026-07-12T08:00:00Z",
  tz_offset_min: null,
  sources: { taken: "exif" },
  camera: {
    make: "Pixel",
    model: "8",
    lens: "Wide",
    f_number: 1.8,
    exposure_s: null,
    iso: 100,
    focal_mm: null,
  },
  place: null,
  location: null,
  description: "",
  width: 1200,
  height: 800,
  duration_ms: null,
  has_motion: false,
  file_name: "a.jpg",
  file_path: null,
  source: { file: "stube:files:file:00000000-0000-7000-8000-000000000001" },
} as unknown as AssetDetails;

const answers = (url: URL) =>
  /\/assets\/[^/]+$/.test(url.pathname) ? json(details) : undefined;

describe("The viewer in German", () => {
  it("opens_a_photo_in_german", async () => {
    open("/", { texts: de, other: answers });
    await fireEvent.click(
      await screen.findByRole("option", { name: /^Foto vom/ }),
    );

    const viewer = within(
      await screen.findByRole("dialog", { name: /^Foto vom 12\. Juli 2026/ }),
    );
    expect(viewer.getByText("Foto 1 von 1 geladenen")).toBeTruthy();
    for (const name of [
      "Fotoinfos",
      "Vergrößern",
      "Favorit",
      "Archivieren",
      "Zu Album hinzufügen",
      "Original herunterladen",
      "Vorheriges Foto",
      "Nächstes Foto",
      "Foto schließen",
    ])
      expect(viewer.getByRole("button", { name })).toBeTruthy();

    await fireEvent.click(viewer.getByRole("button", { name: "Fotoinfos" }));

    const panel = within(
      viewer.getByRole("complementary", { name: "Fotoinfos" }),
    );
    expect(await panel.findByText("Kamera")).toBeTruthy();
    for (const term of ["Datum", "Objektiv", "Einstellungen", "Größe", "Datei"])
      expect(panel.getByText(term)).toBeTruthy();
    expect(panel.getByText(/\(Zeitzone unbekannt\)/)).toBeTruthy();
    expect(
      panel.getByRole("button", { name: "In Dateien öffnen" }),
    ).toBeTruthy();
  });

  it("says_that_a_linked_photo_is_not_there", async () => {
    open(`/asset/${encodeURIComponent(asset(1))}`, {
      texts: de,
      other: (url) =>
        /\/assets\/[^/]+$/.test(url.pathname)
          ? problem("Not found", 404, "urn:stube:problem:not-found")
          : undefined,
    });

    expect(
      await screen.findByRole("heading", {
        name: "Dieses Foto ist nicht verfügbar",
      }),
    ).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "Zurück zur Mediathek" }),
    ).toBeTruthy();
  });

  it("says_with_sie_where_a_date_comes_from", () => {
    const filed = {
      ...details,
      sources: { taken: "file-time" },
    } as unknown as AssetDetails;

    expect(detailRows(filed, "de", deFormal)[0]?.[1]).toContain(
      "(kein Aufnahmedatum; an diesem Tag wurde die Datei hinzugefügt oder zuletzt geändert)",
    );
    const named = {
      ...details,
      tz_offset_min: null,
      sources: { taken: "file-name" },
    } as unknown as AssetDetails;
    expect(detailRows(named, "de", deFormal)[0]?.[1]).toContain(
      "(aus dem Dateinamen; Zeitzone unbekannt)",
    );
  });
});
