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

/** The screen named by a module-relative route, or `undefined` for an unknown path. */
export type Target =
  | { kind: "list" }
  | { kind: "table"; id: string }
  | { kind: "app"; id: string };

const UUID = "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";
const UUID7 =
  "[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}";
const TABLE = /^\/table\/([0-9a-f-]{36})$/;
const APP_ID = new RegExp(`^stube:tables:app:${UUID7}$`);
const TABLE_ID = new RegExp(`^${UUID}$`);
const APP = new RegExp(`^/app/(stube:tables:app:${UUID7})$`);

export function isAppId(value: string): boolean {
  return APP_ID.test(value);
}

export function isTableId(value: string): boolean {
  return TABLE_ID.test(value);
}

export function routeOf(path: string): Target | undefined {
  if (path === "/" || path === "") return { kind: "list" };
  const table = TABLE.exec(path)?.[1];
  if (table !== undefined) return { kind: "table", id: table };
  const app = APP.exec(path)?.[1];
  if (app !== undefined) return { kind: "app", id: app };
  return undefined;
}
