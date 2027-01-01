import type { ProblemError } from "@stube/sdk";
import type {
  Field,
  Row,
  Rule,
  RuleInput,
  Run,
  Table,
  TaskList,
} from "./client.ts";
import type { Texts } from "./texts/index.ts";

export const decimalValue = (row: Row, fieldId: string): string | undefined => {
  const cell = row.cells[fieldId];
  return cell?.kind === "decimal" && cell.value.trim() !== ""
    ? cell.value
    : undefined;
};

interface Decimal {
  sign: number;
  whole: string;
  fraction: string;
}

function parseDecimal(value: string): Decimal | undefined {
  const match = /^([+-]?)(\d+)(?:\.(\d+))?$/.exec(value.trim());
  if (!match) return undefined;
  const whole = (match[2] ?? "0").replace(/^0+/, "") || "0";
  const fraction = (match[3] ?? "").replace(/0+$/, "");
  const sign = whole === "0" && fraction === "" ? 0 : match[1] === "-" ? -1 : 1;
  return { sign, whole, fraction };
}

export function compareDecimal(a: string, b: string): number | undefined {
  const x = parseDecimal(a);
  const y = parseDecimal(b);
  if (!x || !y) return undefined;
  if (x.sign !== y.sign) return x.sign < y.sign ? -1 : 1;
  if (!x.sign) return 0;
  const whole = Math.max(x.whole.length, y.whole.length);
  const fraction = Math.max(x.fraction.length, y.fraction.length);
  const xs = x.whole.padStart(whole, "0") + x.fraction.padEnd(fraction, "0");
  const ys = y.whole.padStart(whole, "0") + y.fraction.padEnd(fraction, "0");
  return (xs < ys ? -1 : xs > ys ? 1 : 0) * x.sign;
}

export type ReviewState = "ready" | "below" | "missing";

export function reviewState(
  stock: string | undefined,
  minimum: string | undefined,
): ReviewState {
  if (stock === undefined || minimum === undefined) return "missing";
  const order = compareDecimal(stock, minimum);
  return order === undefined ? "missing" : order < 0 ? "below" : "ready";
}

export function rowName(row: Row, table: Table, t: Texts): string {
  for (const field of table.fields) {
    if (field.kind !== "text") continue;
    const cell = row.cells[field.id];
    if (cell?.kind === "text" && cell.value.trim() !== "")
      return cell.value.trim();
  }
  return t.row.unnamed;
}

export const canChooseList = (list: TaskList): boolean =>
  list.can_change === true && list.kind !== "private";

export function audienceText(list: TaskList, t: Texts): string {
  const key =
    list.seen_by === "household"
      ? "household"
      : list.seen_by === "people"
        ? "people"
        : list.seen_by === "you"
          ? "you"
          : "unknown";
  return t.audience[key];
}

const problems: Record<string, keyof Texts["problems"]> = {
  validation: "validation",
  forbidden: "forbidden",
  "not-found": "notFound",
  conflict: "conflict",
  "precondition-failed": "precondition",
  unauthenticated: "unauthenticated",
  "rate-limited": "rateLimited",
  "not-ready": "notReady",
};

export function problemWords(problem: ProblemError, t: Texts): string {
  const prefix = "urn:stube:problem:";
  const kind = problem.type.startsWith(prefix)
    ? problem.type.slice(prefix.length)
    : "";
  return t.problems[problems[kind] ?? "failed"];
}

export interface ReviewView {
  definition: RuleInput;
  condition: string;
  effect: string;
  audience: string;
  stockValue: string | undefined;
  minimumValue: string | undefined;
}

export function reviewView(
  t: Texts,
  values: {
    definition: RuleInput;
    stockName: string;
    minimumName: string;
    rowName: string;
    listName: string;
    audience: string;
    stockValue: string | undefined;
    minimumValue: string | undefined;
  },
): ReviewView {
  let condition = t.review.condition(
    values.stockName,
    values.rowName,
    values.minimumName,
  );
  if (values.stockValue !== undefined && values.minimumValue !== undefined)
    condition += ` ${t.review.values(
      t.values.decimal(values.stockValue),
      t.values.decimal(values.minimumValue),
    )}`;
  return {
    definition: values.definition,
    condition,
    effect: t.review.effect(values.definition.label.trim(), values.listName),
    audience: values.audience,
    stockValue: values.stockValue,
    minimumValue: values.minimumValue,
  };
}

const localId = (id: string) => id.slice(-36);
export const tableNameOf = (rule: Rule, tables: readonly Table[], t: Texts) =>
  tables.find((one) => one.id === localId(rule.collection_id ?? ""))?.title ??
  t.list.unknownTable;
export const listNameOf = (rule: Rule, lists: readonly TaskList[], t: Texts) =>
  lists.find((one) => one.id === localId(rule.list_id ?? ""))?.name ??
  t.list.unknownList;

export function runWords(run: Run, t: Texts): string {
  const w = t.history.words;
  if (!run.available) return w.accessEnded;
  const reason = run.reason;
  if (reason === "rule_changed") return w.ruleChanged;
  if (reason === "access_ended") return w.accessEnded;
  if (reason === "temporary_failure") return w.temporary;
  if (reason === "interrupted") return w.interrupted;
  if (reason === "not_accepted") return w.notAccepted;
  if (typeof reason === "string") return w.unknown;
  const status: Partial<Record<Run["status"], string>> = {
    pending: w.pending,
    running: w.running,
    succeeded: w.succeeded,
    cancelled: w.ruleChanged,
    stopped: w.accessEnded,
  };
  return status[run.status] ?? w.unknown;
}

export function runExtra(run: Run, t: Texts): string {
  if (!run.available || run.status === "succeeded") return "";
  if (run.uncertain === true) return t.history.maybe;
  if (run.status === "pending" || run.status === "running") return "";
  return t.history.nothing;
}

export const stoppedRun = (one: Run): Run =>
  one.available
    ? { id: one.id, rule_id: one.rule_id, available: false, status: "stopped" }
    : one;

export const stoppedRuns = (runs: readonly Run[]): Run[] =>
  runs.map(stoppedRun);
export const liveRun = (one: Run) =>
  one.available && (one.status === "pending" || one.status === "running");

export const badRun = (one: Run) => !liveRun(one) && one.status !== "succeeded";

export const retryable = (one: Run) => one.available && one.can_retry === true;

export function timeFormatter(locale: string, timeZone: string) {
  const format = new Intl.DateTimeFormat(locale, {
    dateStyle: "medium",
    timeStyle: "short",
    timeZone,
  });
  return (at: string) => format.format(new Date(at));
}

export function mergeRuns(
  current: readonly Run[] | undefined,
  fresh: readonly Run[],
  first: boolean,
): Run[] {
  const existing = current ?? [];
  const known = new Set(existing.map((one) => one.id));
  const incoming = new Map(fresh.map((one) => [one.id, one]));
  const added = [...incoming.values()].filter((one) => !known.has(one.id));
  const updated = existing.map((one) => incoming.get(one.id) ?? one);
  return first ? [...added, ...updated] : [...updated, ...added];
}

export type Screen =
  | { name: "list" }
  | { name: "new" }
  | { name: "edit"; id: string }
  | { name: "history"; id: string };

const localRule =
  /^\/rule\/([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\/(edit|history)$/i;

export const validRuleId = (id: string): boolean =>
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(id);

export function routeOf(path: string): Screen | undefined {
  if (path === "/" || path === "") return { name: "list" };
  if (path === "/new") return { name: "new" };
  const match =
    localRule.exec(path) ?? /^\/rule\/([^/]+)\/(edit|history)$/.exec(path);
  if (!match) return undefined;
  return {
    name: match[2]?.toLowerCase() === "history" ? "history" : "edit",
    id: (match[1] ?? "").toLowerCase(),
  };
}

export function sameScreen(a: Screen, b: Screen): boolean {
  return a.name === b.name && (!("id" in a) || ("id" in b && a.id === b.id));
}

export function sameDefinition(a: RuleInput, b: RuleInput): boolean {
  return (
    a.collection_id === b.collection_id &&
    a.row_id === b.row_id &&
    a.stock_field_id === b.stock_field_id &&
    a.minimum_field_id === b.minimum_field_id &&
    a.list_id === b.list_id &&
    a.label.trim() === b.label.trim()
  );
}

export const decimalFields = (table: Table): Field[] =>
  table.fields.filter((field) => field.kind === "decimal");

export const usableTable = (table: Table): boolean =>
  decimalFields(table).length >= 2;

export const firstTextField = (table: Table): Field | undefined =>
  table.fields.find((field) => field.kind === "text");

export const fieldError = (
  problem: ProblemError | undefined,
  pointer: string,
): string | undefined =>
  problem?.errors.find((error) => error.pointer === pointer)?.detail;
