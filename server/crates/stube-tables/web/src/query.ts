import type { paths } from "@stube/sdk/openapi";
import type { TableSort } from "@stube/ui";
import type { Field } from "./client.ts";
import { displayCell } from "./model.ts";
import { texts } from "./texts/index.ts";

export type RowParams = NonNullable<
  paths["/api/tables/v1/tables/{id}/rows"]["get"]["parameters"]["query"]
>;

export interface AppliedFilter {
  field: string;
  value: string;
}

export type FilterCheck =
  | { kind: "none" }
  | { kind: "invalid"; message: string }
  | { kind: "ready"; filter: AppliedFilter };

export function checkFilter(
  fields: readonly Field[],
  fieldId: string,
  raw: string,
): FilterCheck {
  const field = fields.find((one) => one.id === fieldId);
  const text = raw.trim();
  if (!field || text === "") return { kind: "none" };
  if (field.kind === "boolean") {
    const t = texts().filter;
    const lower = text.toLowerCase();
    const value = [t.true, t.false].includes(lower)
      ? String(lower === t.true)
      : undefined;
    if (value !== undefined)
      return { kind: "ready", filter: { field: field.id, value } };
    return { kind: "invalid", message: t.enterBoolean };
  }
  if (field.kind === "decimal") {
    const typed = texts().values.typedDecimal(text);
    if ("problem" in typed) return { kind: "invalid", message: typed.problem };
    return { kind: "ready", filter: { field: field.id, value: typed.value } };
  }
  return { kind: "ready", filter: { field: field.id, value: text } };
}

export function hasQuery(
  fields: readonly Field[],
  filter: AppliedFilter | null,
  sort: TableSort,
): boolean {
  return (
    (filter !== null && fields.some((field) => field.id === filter.field)) ||
    (sort !== null && fields.some((field) => field.id === sort.column))
  );
}

/** The filter as the rows write it: a number, a date or a yes the way the person reads it. */
export function filterWords(
  fields: readonly Field[],
  filter: AppliedFilter,
): string | undefined {
  const field = fields.find((one) => one.id === filter.field);
  if (!field) return undefined;
  const { kind, name } = field;
  const shown = displayCell(
    kind === "boolean"
      ? { kind, value: filter.value === "true" }
      : { kind, value: filter.value },
  );
  return texts().filter.applied(name, shown);
}

export function rowParams(
  fields: readonly Field[],
  filter: AppliedFilter | null,
  sort: TableSort,
  cursor: string | null,
): RowParams {
  const params: RowParams = { limit: 50 };
  if (cursor !== null) params.cursor = cursor;
  const field =
    filter === null ? undefined : fields.find((one) => one.id === filter.field);
  if (filter && field) {
    params.filter_field = field.id;
    params.filter_kind = field.kind;
    params.filter_value = filter.value;
  }
  if (sort) {
    const by = fields.find((one) => one.id === sort.column);
    if (by) {
      params.sort_field = by.id;
      params.descending = sort.direction === "descending";
    }
  }
  return params;
}
