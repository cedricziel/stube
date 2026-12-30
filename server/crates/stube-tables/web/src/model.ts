import type { Cell, Field, FieldKind, Row, Table } from "./client.ts";

export const kindLabel = (kind: FieldKind): string =>
  kind === "text"
    ? "Text"
    : kind === "decimal"
      ? "Decimal"
      : kind === "date"
        ? "Date"
        : "Boolean";

export function displayCell(cell: Cell | undefined): string {
  if (cell === undefined) return "";
  if (cell.kind === "boolean") return cell.value ? "Yes" : "No";
  return cell.value;
}

export function rowSummary(row: Row, fields: readonly Field[]): string {
  for (const field of fields) {
    const text = displayCell(row.cells[field.id]);
    if (text !== "") return text;
  }
  return "blank row";
}

export function roleLabel(role: Table["role"]): string {
  return role === "owner" ? "Owner" : role === "editor" ? "Editor" : "Reader";
}

/** The table ID of a module-relative route, `null` at discovery and `undefined` elsewhere. */
export function tableIdFromPath(path: string): string | null | undefined {
  if (path === "/" || path === "") return null;
  const match = /^\/table\/([0-9a-f-]{36})$/.exec(path);
  return match?.[1];
}
