import "../../../../../web/packages/tokens/dist/tokens.css";
import { createTestContext, type TestContext } from "@stube/sdk/testing";
import type { CollectionEvent, ProblemError, WindowHandle } from "@stube/sdk";
import type { components, paths } from "@stube/sdk/openapi";

export type Schema = components["schemas"];
export type Table = Schema["HouseholdTable"];
export type Field = Schema["TableField"];
export type Row = Schema["TableRow"];
export type Cell = Schema["TableCell"];
export type List = Schema["TaskList"];
export type Rule =
  paths["/api/workflows/v1/rules"]["get"]["responses"][200]["content"]["application/json"]["items"][number];
export type RuleInput =
  paths["/api/workflows/v1/rules"]["post"]["requestBody"]["content"]["application/json"];
export type Run =
  paths["/api/workflows/v1/rules/{id}/runs"]["get"]["responses"][200]["content"]["application/json"]["items"][number];

export const tableId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b10";
export const otherTableId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b15";
export const oneDecimalTableId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b1a";
export const nameField = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b11";
export const stockField = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b12";
export const minField = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b13";
export const otherNameField = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b16";
export const spareField = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b17";
export const limitField = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b18";
export const countField = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b1b";
export const rowId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b20";
export const breadRowId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b21";
export const oilRowId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b22";
export const listId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6c30";
export const privateListId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6c31";
export const readOnlyListId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6c32";
export const ruleId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6d40";
export const secondRuleId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6d41";
export const runId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6e50";
export const secondRunId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6e51";
export const thirdRunId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6e52";
export const fourthRunId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6e53";

export const pantry: Table = {
  id: tableId,
  title: "Pantry",
  revision: 1,
  role: "owner",
  fields: [
    { id: nameField, name: "Name", kind: "text" },
    { id: stockField, name: "Stock", kind: "decimal" },
    { id: minField, name: "Minimum", kind: "decimal" },
  ],
};

export const garage: Table = {
  id: otherTableId,
  title: "Garage",
  revision: 1,
  role: "owner",
  fields: [
    { id: otherNameField, name: "Thing", kind: "text" },
    { id: spareField, name: "Spare", kind: "decimal" },
    { id: limitField, name: "Limit", kind: "decimal" },
  ],
};

export const oneDecimal: Table = {
  id: oneDecimalTableId,
  title: "One number",
  revision: 1,
  role: "owner",
  fields: [
    { id: "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b1c", name: "Label", kind: "text" },
    { id: countField, name: "Count", kind: "decimal" },
  ],
};

export const milk: Row = {
  id: rowId,
  revision: 1,
  cells: {
    [nameField]: { kind: "text", value: "Milk" },
    [stockField]: { kind: "decimal", value: "5" },
    [minField]: { kind: "decimal", value: "2" },
  },
};

export const bread: Row = {
  id: breadRowId,
  revision: 1,
  cells: {
    [nameField]: { kind: "text", value: "Bread" },
    [stockField]: { kind: "decimal", value: "1" },
    [minField]: { kind: "decimal", value: "2" },
  },
};

export const oil: Row = {
  id: oilRowId,
  revision: 1,
  cells: {
    [otherNameField]: { kind: "text", value: "Oil" },
    [spareField]: { kind: "decimal", value: "9" },
    [limitField]: { kind: "decimal", value: "1" },
  },
};

export const shopping: List = {
  id: listId,
  name: "Shopping",
  revision: 1,
  legacy: null,
  kind: "shared",
  can_change: true,
  seen_by: "household",
  tasks: 0,
};

export const privateList: List = {
  id: privateListId,
  name: "My private",
  revision: 1,
  legacy: null,
  kind: "private",
  can_change: true,
  seen_by: "you",
  tasks: 0,
};

export const readOnlyList: List = {
  id: readOnlyListId,
  name: "Read only",
  revision: 1,
  legacy: null,
  kind: "shared",
  can_change: false,
  seen_by: "household",
  tasks: 0,
};

export function definition(overrides: Partial<RuleInput> = {}): RuleInput {
  return {
    collection_id: `stube:tables:collection:${tableId}`,
    row_id: `stube:tables:record:${rowId}`,
    stock_field_id: `stube:tables:field:${stockField}`,
    minimum_field_id: `stube:tables:field:${minField}`,
    list_id: `stube:tasks:list:${listId}`,
    label: "Milk",
    ...overrides,
  };
}

export function rule(
  overrides: Partial<Rule> = {},
  input: RuleInput = definition(),
): Rule {
  return {
    id: `stube:workflows:rule:${ruleId}`,
    revision: 1,
    enabled: false,
    available: true,
    label: input.label,
    collection_id: input.collection_id,
    row_id: input.row_id,
    stock_field_id: input.stock_field_id,
    minimum_field_id: input.minimum_field_id,
    list_id: input.list_id,
    ...overrides,
  };
}

export function run(overrides: Partial<Run> = {}): Run {
  return {
    id: `stube:workflows:run:${runId}`,
    rule_id: `stube:workflows:rule:${ruleId}`,
    available: true,
    status: "failed",
    reason: "temporary_failure",
    uncertain: true,
    can_retry: true,
    created_at: "2027-01-01T10:00:00Z",
    updated_at: "2027-01-01T10:00:05Z",
    ...overrides,
  };
}

export function problem(
  status: number,
  type: string,
  title: string,
  extra: Record<string, unknown> = {},
): Response {
  return Response.json(
    { type, title, status, ...extra },
    { status, headers: { "Content-Type": "application/problem+json" } },
  );
}

export function refused(status = 403, title = "Forbidden") {
  return problem(
    status,
    status === 404
      ? "urn:stube:problem:not-found"
      : status === 401
        ? "urn:stube:problem:unauthenticated"
        : "urn:stube:problem:forbidden",
    title,
  );
}

export interface Sent {
  method: string;
  path: string;
  search: URLSearchParams;
  headers: Headers;
  body: unknown;
}

export interface Call {
  method: string;
  path: string;
  search: URLSearchParams;
  headers: Headers;
  body: unknown;
  text: string;
}

type Intercept = (
  call: Call,
) => Response | Promise<Response | "drop" | undefined> | "drop" | undefined;

interface Stored {
  method: string;
  path: string;
  text: string;
  body: string;
  status: number;
  headers: [string, string][];
  contentType: string | null;
}

/** The Workflows, Tables and Tasks API behind the generated clients. */
export class Fake {
  tables: Table[] = [];
  rows = new Map<string, Row[]>();
  lists: List[] = [];
  rules: Rule[] = [];
  runs: Run[] = [];
  rulePageLimit: number | undefined;
  runPageLimit: number | undefined;
  rowPageLimit: number | undefined;
  listPageLimit: number | undefined;
  denied: number | undefined;
  before: Intercept | undefined;
  after: Intercept | undefined;
  readonly sent: Sent[] = [];
  readonly subscribed: string[][] = [];
  private next = 1;
  private stored = new Map<string, Stored>();
  private windowListeners = new Set<(win: WindowHandle) => void>();
  private eventListeners = new Set<(event: CollectionEvent) => void>();
  private windowObject: WindowHandle | undefined;
  private focused = true;
  private inFlight = 0;

  /** How many fetches this fake has not answered yet. */
  get openRequests(): number {
    return this.inFlight;
  }

  static json(body: unknown, status = 200, headers?: HeadersInit) {
    return Response.json(body, {
      status,
      ...(headers === undefined ? {} : { headers }),
    });
  }

  private uuid(): string {
    const n = String(this.next++).padStart(2, "0");
    return `0193a4f2-7c1e-7b3a-9f00-4d2c1a7e7e${n}`;
  }

  private immutable<T>(value: T): T {
    return structuredClone(value);
  }

  private tag(headers: Headers): number | undefined {
    const raw = headers.get("If-Match");
    if (raw === null) return undefined;
    const trimmed = raw.trim();
    let value = trimmed;
    if (trimmed.startsWith('"') && trimmed.endsWith('"')) {
      try {
        value = JSON.parse(trimmed) as string;
      } catch {
        return undefined;
      }
    }
    return /^-?\d+$/.test(value) ? Number(value) : undefined;
  }

  private findRule(id: string) {
    return this.rules.find((one) => one.id.slice(-36) === id);
  }

  private remember(
    key: string,
    call: Call,
    response: Response,
  ): Promise<Response> {
    return response
      .clone()
      .text()
      .then((text) => {
        this.stored.set(key, {
          method: call.method,
          path: call.path,
          text: call.text,
          body: text,
          status: response.status,
          headers: [...response.headers.entries()],
          contentType: response.headers.get("content-type"),
        });
        return response;
      });
  }

  private replay(key: string, call: Call): Response | undefined {
    const stored = this.stored.get(key);
    if (!stored) return undefined;
    if (
      stored.method !== call.method ||
      stored.path !== call.path ||
      stored.text !== call.text
    )
      return problem(422, "urn:stube:problem:validation", "Validation failed", {
        detail: "Idempotency key reused for another request.",
      });
    const headers = new Headers();
    for (const [name, value] of stored.headers) headers.set(name, value);
    const body =
      stored.status === 204 || stored.status === 205 || stored.status === 304
        ? null
        : stored.body;
    return new Response(body, { status: stored.status, headers });
  }

  private route(call: Call): Response {
    const { method, path, search, headers, body } = call;
    if (this.denied !== undefined)
      return refused(
        this.denied,
        this.denied === 404 ? "Not found" : "Access revoked",
      );
    if (path === "/api/workflows/v1/rules") {
      if (method === "GET") {
        const offset = Number(search.get("cursor") ?? 0);
        const limit = this.rulePageLimit ?? Number(search.get("limit") ?? 50);
        const items = this.rules.slice(offset, offset + limit);
        const end = offset + items.length;
        return Fake.json({
          items: this.immutable(items),
          next_cursor: end < this.rules.length ? String(end) : null,
        });
      }
      if (method === "POST") {
        const input = body as RuleInput;
        const label = input.label.trim();
        if (label.length < 1 || label.length > 200)
          return problem(
            400,
            "urn:stube:problem:validation",
            "Validation failed",
            {
              errors: [
                {
                  pointer: "/label",
                  detail: "Use 1 to 200 characters without control characters.",
                },
              ],
            },
          );
        if (
          !this.tables.some(
            (table) =>
              `stube:tables:collection:${table.id}` === input.collection_id,
          ) ||
          !this.lists.some(
            (list) => `stube:tasks:list:${list.id}` === input.list_id,
          )
        )
          return refused(404, "Not found");
        const made: Rule = {
          id: `stube:workflows:rule:${this.uuid()}`,
          revision: 1,
          enabled: false,
          available: true,
          label,
          collection_id: input.collection_id,
          row_id: input.row_id,
          stock_field_id: input.stock_field_id,
          minimum_field_id: input.minimum_field_id,
          list_id: input.list_id,
        };
        this.rules.push(made);
        return Fake.json(this.immutable(made), 201, {
          ETag: JSON.stringify(String(made.revision)),
        });
      }
    }
    const runsAt = /^\/api\/workflows\/v1\/rules\/([^/]+)\/runs$/.exec(path);
    if (runsAt) {
      const found = this.findRule(runsAt[1] ?? "");
      if (!found) return refused(404, "Not found");
      if (method !== "GET") return refused(404, "Not found");
      const own = this.runs.filter(
        (one) => one.rule_id.slice(-36) === runsAt[1],
      );
      const offset = Number(search.get("cursor") ?? 0);
      const limit = this.runPageLimit ?? Number(search.get("limit") ?? 50);
      const items = own.slice(offset, offset + limit);
      const end = offset + items.length;
      return Fake.json({
        items: this.immutable(items),
        next_cursor: end < own.length ? String(end) : null,
      });
    }
    const runAt = /^\/api\/workflows\/v1\/runs\/([^/]+)(?:\/retry)?$/.exec(
      path,
    );
    if (runAt) {
      const found = this.runs.find((one) => one.id.slice(-36) === runAt[1]);
      if (!found) return refused(404, "Not found");
      if (path.endsWith("/retry")) {
        if (method !== "POST") return refused(404, "Not found");
        if (!found.can_retry)
          return problem(409, "urn:stube:problem:conflict", "Conflict");
        const updated: Run = {
          ...found,
          status: "pending",
          reason: null,
          uncertain: found.status === "running" || found.uncertain === true,
          can_retry: false,
        };
        this.runs = this.runs.map((one) => (one === found ? updated : one));
        return Fake.json(this.immutable(updated));
      }
      if (method !== "GET") return refused(404, "Not found");
      return Fake.json(this.immutable(found));
    }
    const ruleAt =
      /^\/api\/workflows\/v1\/rules\/([^/]+)(?:\/(enable|disable))?$/.exec(
        path,
      );
    if (ruleAt) {
      const found = this.findRule(ruleAt[1] ?? "");
      if (!found) return refused(404, "Not found");
      if (ruleAt[2] === undefined) {
        if (method === "GET") return Fake.json(this.immutable(found));
        if (method === "PUT") {
          const tag = this.tag(headers);
          if (tag === undefined)
            return problem(
              412,
              "urn:stube:problem:precondition-failed",
              "Precondition failed",
            );
          if (tag !== found.revision || found.enabled)
            return problem(409, "urn:stube:problem:conflict", "Conflict");
          if (!found.available) return refused(404, "Not found");
          const input = body as RuleInput;
          const label = input.label.trim();
          if (label.length < 1 || label.length > 200)
            return problem(
              400,
              "urn:stube:problem:validation",
              "Validation failed",
              {
                errors: [
                  {
                    pointer: "/label",
                    detail:
                      "Use 1 to 200 characters without control characters.",
                  },
                ],
              },
            );
          if (
            !this.tables.some(
              (table) =>
                `stube:tables:collection:${table.id}` === input.collection_id,
            ) ||
            !this.lists.some(
              (list) => `stube:tasks:list:${list.id}` === input.list_id,
            )
          )
            return refused(404, "Not found");
          found.label = label;
          found.collection_id = input.collection_id;
          found.row_id = input.row_id;
          found.stock_field_id = input.stock_field_id;
          found.minimum_field_id = input.minimum_field_id;
          found.list_id = input.list_id;
          found.revision += 1;
          return Fake.json(this.immutable(found), 200, {
            ETag: JSON.stringify(String(found.revision)),
          });
        }
        if (method === "DELETE") {
          const tag = this.tag(headers);
          if (tag === undefined)
            return problem(
              412,
              "urn:stube:problem:precondition-failed",
              "Precondition failed",
            );
          if (tag !== found.revision)
            return problem(409, "urn:stube:problem:conflict", "Conflict");
          this.rules = this.rules.filter((one) => one !== found);
          return new Response(null, { status: 204 });
        }
        return refused(404, "Not found");
      }
      if (method !== "POST") return refused(404, "Not found");
      const tag = this.tag(headers);
      if (tag === undefined)
        return problem(
          412,
          "urn:stube:problem:precondition-failed",
          "Precondition failed",
        );
      if (tag !== found.revision)
        return problem(409, "urn:stube:problem:conflict", "Conflict");
      if (ruleAt[2] === "enable") {
        const input = body as RuleInput;
        if (
          found.enabled ||
          !found.available ||
          found.label !== input.label.trim() ||
          found.collection_id !== input.collection_id ||
          found.row_id !== input.row_id ||
          found.stock_field_id !== input.stock_field_id ||
          found.minimum_field_id !== input.minimum_field_id ||
          found.list_id !== input.list_id
        )
          return problem(409, "urn:stube:problem:conflict", "Conflict");
        found.enabled = true;
        found.revision += 1;
      } else {
        if (found.enabled) {
          found.enabled = false;
          found.revision += 1;
        }
      }
      return Fake.json(this.immutable(found), 200, {
        ETag: JSON.stringify(String(found.revision)),
      });
    }
    if (path === "/api/tables/v1/tables" && method === "GET")
      return Fake.json({ items: this.immutable(this.tables) });
    const tableDetail = /^\/api\/tables\/v1\/tables\/([^/]+)$/.exec(path);
    if (tableDetail) {
      const table = this.tables.find((one) => one.id === tableDetail[1]);
      if (!table) return refused(404, "Not found");
      if (method !== "GET") return refused(404, "Not found");
      return Fake.json(this.immutable(table));
    }
    const rowDetail =
      /^\/api\/tables\/v1\/tables\/([^/]+)\/rows\/([^/]+)$/.exec(path);
    if (rowDetail) {
      const table = this.tables.find((one) => one.id === rowDetail[1]);
      if (!table) return refused(404, "Not found");
      if (method !== "GET") return refused(404, "Not found");
      const rows = this.rows.get(table.id) ?? [];
      const row = rows.find((one) => one.id === rowDetail[2]);
      return row ? Fake.json(this.immutable(row)) : refused(404, "Not found");
    }
    const rowsAt = /^\/api\/tables\/v1\/tables\/([^/]+)\/rows$/.exec(path);
    if (rowsAt) {
      const table = this.tables.find((one) => one.id === rowsAt[1]);
      if (!table) return refused(404, "Not found");
      if (method !== "GET") return refused(404, "Not found");
      let rows = this.rows.get(table.id) ?? [];
      const filterField = search.get("filter_field");
      const filterKind = search.get("filter_kind");
      const filterValue = search.get("filter_value");
      if (filterField && filterKind && filterValue !== null) {
        rows = rows.filter((row) => {
          const cell = row.cells[filterField];
          if (!cell) return false;
          if (filterKind === "text" && cell.kind === "text")
            return cell.value.toLowerCase().includes(filterValue.toLowerCase());
          return cell.kind === filterKind && String(cell.value) === filterValue;
        });
      }
      const offset = Number(search.get("cursor") ?? 0);
      const limit = this.rowPageLimit ?? Number(search.get("limit") ?? 50);
      const items = rows.slice(offset, offset + limit);
      const end = offset + items.length;
      return Fake.json({
        items: this.immutable(items),
        next_cursor: end < rows.length ? String(end) : null,
      });
    }
    if (path === "/api/tasks/v1/lists" && method === "GET") {
      const offset = Number(search.get("cursor") ?? 0);
      const limit = this.listPageLimit ?? Number(search.get("limit") ?? 50);
      const items = this.lists.slice(offset, offset + limit);
      const end = offset + items.length;
      return Fake.json({
        items: this.immutable(items),
        next_cursor: end < this.lists.length ? String(end) : null,
      });
    }
    return refused(404, "Not found");
  }

  fetch = async (input: string, init?: RequestInit): Promise<Response> => {
    this.inFlight++;
    try {
      await Promise.resolve();
      const url = new URL(input, "https://stube.example");
      const method = (init?.method ?? "GET").toUpperCase();
      const headers = new Headers(init?.headers);
      const text = typeof init?.body === "string" ? init.body : "";
      const body = text === "" ? undefined : (JSON.parse(text) as unknown);
      const call: Call = {
        method,
        path: url.pathname,
        search: url.searchParams,
        headers,
        body,
        text,
      };
      this.sent.push(call);
      if (this.before !== undefined) {
        const answer = await this.before(call);
        if (answer === "drop") throw new TypeError("Failed to fetch");
        if (answer !== undefined) return answer;
      }
      const key =
        method === "GET"
          ? undefined
          : (headers.get("Idempotency-Key") ?? undefined);
      let response: Response;
      if (key !== undefined) {
        const replay = this.replay(key, call);
        if (replay !== undefined) response = replay;
        else response = await this.remember(key, call, this.route(call));
      } else response = this.route(call);
      if (this.after !== undefined) {
        const answer = await this.after(call);
        if (answer === "drop") throw new TypeError("Failed to fetch");
        if (answer !== undefined) return answer;
      }
      return response;
    } finally {
      this.inFlight--;
    }
  };

  /** Tells subscribers to read everything again, as the shell's reset does. */
  resync(): void {
    for (const listener of this.eventListeners) listener({ kind: "reset" });
  }

  /** Leaves and returns to the window, as a focus change does. */
  focusAgain(): void {
    if (!this.windowObject) return;
    this.focused = false;
    for (const listener of this.windowListeners)
      listener({ ...this.windowObject, focused: false });
    this.focused = true;
    for (const listener of this.windowListeners)
      listener({ ...this.windowObject, focused: true });
  }

  context(route = "/", locale = "en"): TestContext {
    const base = createTestContext({
      route,
      session: { locale, timeZone: "UTC" },
    });
    const isFocused = () => this.focused;
    const subscribeWindow = (cb: (win: WindowHandle) => void) => {
      this.windowListeners.add(cb);
      return () => {
        this.windowListeners.delete(cb);
      };
    };
    const windowObject: WindowHandle = {
      ...base.window,
      get focused() {
        return isFocused();
      },
      onStateChange: subscribeWindow,
    };
    this.windowObject = windowObject;
    const events = {
      subscribe: (
        collections: readonly string[],
        cb: (event: CollectionEvent) => void,
      ) => {
        this.subscribed.push([...collections]);
        this.eventListeners.add(cb);
        return () => {
          this.eventListeners.delete(cb);
        };
      },
    };
    return Object.defineProperties(Object.create(null) as object, {
      ...Object.getOwnPropertyDescriptors(base),
      api: {
        value: { ...base.api, fetch: this.fetch },
        enumerable: true,
      },
      window: { value: windowObject, enumerable: true },
      events: { value: events, enumerable: true },
    }) as TestContext;
  }
}

export function problemFrom(error: unknown): ProblemError | undefined {
  return error as ProblemError | undefined;
}
