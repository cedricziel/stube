import type { Cell, Field, FieldKind, Row, Table } from "./client.ts";
import { texts } from "./texts/index.ts";

export const kindLabel = (kind: FieldKind): string => texts().kinds[kind];

export function displayCell(cell: Cell | undefined): string {
  if (cell === undefined) return "";
  if (cell.kind === "boolean") return cell.value ? texts().yes : texts().no;
  if (cell.kind === "decimal") return texts().values.decimal(cell.value);
  if (cell.kind === "date") return texts().values.date(cell.value);
  return cell.value;
}

export function rowSummary(row: Row, fields: readonly Field[]): string {
  for (const field of fields) {
    const text = displayCell(row.cells[field.id]);
    if (text !== "") return text;
  }
  return texts().blankRow;
}

export function roleLabel(role: Table["role"]): string {
  return texts().roles[role];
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
