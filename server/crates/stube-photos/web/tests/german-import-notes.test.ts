import { describe, expect, it } from "vitest";
import { NOTES, sayNote } from "../src/library-notes.ts";
import { RESULT } from "../src/library-import.ts";
import { receiptCsv, tally } from "../src/library-receipt.ts";
import { importDe, importDeFormal } from "../src/texts/import-de.ts";
import { importEn } from "../src/texts/import-en.ts";

describe("What an import finds, in German", () => {
  it("says_every_note_in_german", () => {
    for (const note of [...Object.values(NOTES), ...Object.values(RESULT)])
      for (const words of [importDe, importDeFormal])
        expect(sayNote(note, words), note).not.toBe(note);
  });

  it("keeps_the_names_and_numbers_of_a_note", () => {
    expect(
      sayNote("Left out because a.jpg is in the trash of the export", importDe),
    ).toBe("Ausgelassen, weil a.jpg im Papierkorb des Exports liegt");
    expect(sayNote("2 could not be added", importDe)).toBe(
      "2 konnten nicht hinzugefügt werden",
    );
    expect(sayNote("1 of its items are not in Photos yet", importDe)).toBe(
      "1 Objekt davon ist noch nicht in Fotos",
    );
  });

  it("leaves_english_and_what_the_server_said_as_they_are", () => {
    expect(sayNote(NOTES.empty, importEn)).toBe(NOTES.empty);
    expect(sayNote("Some refusal of the server", importDe)).toBe(
      "Some refusal of the server",
    );
  });

  it("writes_the_receipt_and_its_counts_in_german", () => {
    const lines = [
      { path: "a.jpg", result: RESULT.imported, note: NOTES.late },
    ];

    expect(receiptCsv(lines, importDe)).toContain(
      '"Datei","Ergebnis","Hinweis"',
    );
    expect(receiptCsv(lines, importDe)).toContain(
      '"a.jpg","Importiert","Importiert, aber noch nicht in Fotos"',
    );
    expect(tally(lines, importDe)).toEqual([{ label: "Importiert", value: 1 }]);
  });
});
