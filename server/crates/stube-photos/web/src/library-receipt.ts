import { type ReceiptLine, RESULT } from "./library-import.ts";
import { sayNote } from "./library-notes.ts";
import { importEn, type ImportTexts } from "./texts/import-en.ts";

/** A cell a spreadsheet shows as it is: names come from the export, so none may run as a formula. */
const cell = (value: string): string =>
  `"${(/^[\s]*[=+\-@]/.test(value) ? `'${value}` : value).replace(/"/g, '""')}"`;

/** The receipt as CSV (RFC 4180), marked as UTF-8. */
export const receiptCsv = (
  lines: readonly ReceiptLine[],
  texts: ImportTexts = importEn,
): string =>
  `\uFEFF${[
    [texts.csv.file, texts.csv.result, texts.csv.note],
    ...lines.map((l) => [
      l.path,
      sayNote(l.result, texts),
      sayNote(l.note, texts),
    ]),
  ]
    .map((row) => row.map(cell).join(","))
    .join("\r\n")}\r\n`;

/** How many entries ended each way. */
export function tally(
  lines: readonly ReceiptLine[],
  texts: ImportTexts = importEn,
): readonly { label: string; value: number }[] {
  const counts = new Map<string, number>();
  for (const { result } of lines)
    counts.set(result, (counts.get(result) ?? 0) + 1);
  return [...new Set(Object.values(RESULT))].flatMap((result) => {
    const value = counts.get(result);
    return value ? [{ label: sayNote(result, texts), value }] : [];
  });
}
