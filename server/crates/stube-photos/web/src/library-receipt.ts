import { type ReceiptLine, RESULT } from "./library-import.ts";

/** A cell a spreadsheet shows as it is: names come from the export, so none may run as a formula. */
const cell = (value: string): string => `"${(/^[\s]*[=+\-@]/.test(value) ? `'${value}` : value).replace(/"/g, '""')}"`;

/** The receipt as CSV (RFC 4180), marked as UTF-8. */
export const receiptCsv = (lines: readonly ReceiptLine[]): string =>
  `\uFEFF${[["File", "Result", "Note"], ...lines.map((l) => [l.path, l.result, l.note])]
    .map((row) => row.map(cell).join(","))
    .join("\r\n")}\r\n`;

/** How many entries ended each way. */
export function tally(lines: readonly ReceiptLine[]): readonly { label: string; value: number }[] {
  const counts = new Map<string, number>();
  for (const { result } of lines) counts.set(result, (counts.get(result) ?? 0) + 1);
  return [...new Set(Object.values(RESULT))].flatMap((label) => {
    const value = counts.get(label);
    return value ? [{ label, value }] : [];
  });
}
