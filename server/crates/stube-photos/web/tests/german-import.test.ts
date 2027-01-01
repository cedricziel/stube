import { fireEvent, render, screen } from "@testing-library/svelte";
import { createTestContext } from "@stube/sdk/testing";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import ImportLibrary from "../src/ImportLibrary.svelte";
import { libraryImport } from "../src/library-imports.ts";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import { PHOTOS_TEXTS } from "../src/texts/index.ts";
import { sizeText } from "../src/download.ts";
import { importDe, importDeFormal } from "../src/texts/import-de.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { json, libraryServer, picked } from "./library-server.ts";

beforeAll(polyfillDialog);
afterEach(() => {
  libraryImport.reset();
});

function open(texts: typeof de) {
  const server = libraryServer();
  const base = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: "/",
  });
  const ctx = {
    ...base,
    api: { ...base.api, fetch: server.api.fetch.bind(server.api) },
  };
  render(ImportLibrary, {
    props: { ctx, open: true, onlanded: () => undefined },
    context: new Map([[PHOTOS_TEXTS, texts]]),
  });
}

describe("Importing a library in German", () => {
  it("asks_for_the_export_and_says_what_it_will_do", async () => {
    open(de);

    expect(
      screen.getByRole("dialog", { name: "Exportierte Mediathek importieren" }),
    ).toBeTruthy();
    expect(screen.getByRole("button", { name: "Ordner wählen" })).toBeTruthy();
    await fireEvent.change(screen.getByLabelText("Exportordner"), {
      target: {
        files: [
          picked(
            "Export/Holiday/metadata.json",
            JSON.stringify({ title: "Holiday" }),
          ),
          picked("Export/Holiday/a.jpg", "A"),
          picked("Export/Holiday/a.jpg.json", json()),
        ],
      },
    });

    expect(
      await screen.findByRole("button", { name: /^1 Objekt importieren \(/ }),
    ).toBeTruthy();
    expect(
      screen.getByText(/Nur du kannst die importierten Fotos und Alben sehen/),
    ).toBeTruthy();
    expect(screen.getByText("Alben (1)")).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "Anderen Export wählen" }),
    ).toBeTruthy();
  });

  it("speaks_formally_when_asked_to", () => {
    open(deFormal);

    expect(
      screen.getByText(
        /Wählen Sie die Mediathek, die Sie heruntergeladen haben/,
      ),
    ).toBeTruthy();
  });

  it("counts_one_file_and_two_before_and_after_the_import", () => {
    for (const words of [importDe, importDeFormal]) {
      expect(words.refused(1, false)).toMatch(
        /^1 Datei kann nicht importiert werden\./,
      );
      expect(words.refused(2, false)).toMatch(
        /^2 Dateien können nicht importiert werden\./,
      );
      expect(words.refused(1, true)).toMatch(
        /^1 Datei wurde nicht importiert\./,
      );
      expect(words.refused(2, true)).toMatch(
        /^2 Dateien wurden nicht importiert\./,
      );
    }
  });

  it("keeps_a_size_and_its_unit_together", () => {
    for (const locale of ["en", "de"])
      for (const bytes of [2, 2_500_000])
        expect(sizeText(bytes, locale), locale).not.toContain(" ");
  });

  it("says_why_an_item_is_not_in_the_own_space", () => {
    expect(importDe.shared(1)).toContain(
      "oder weil es aus einem Ordner auf den Festplatten des Servers kommt.",
    );
    expect(importDeFormal.shared(2)).toContain(
      "oder weil sie aus einem Ordner auf den Festplatten des Servers kommen.",
    );
  });
});
