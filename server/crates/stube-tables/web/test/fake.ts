import "../../../../../web/packages/tokens/dist/tokens.css";
import { createTestContext, type TestContext } from "@stube/sdk/testing";
import type { components } from "@stube/sdk/openapi";

export type Schema = components["schemas"];
export type Table = Schema["HouseholdTable"];
export type Field = Schema["TableField"];
export type FieldKind = Schema["TableFieldKind"];
export type Row = Schema["TableRow"];
export type Cell = Schema["TableCell"];

export const tableId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";
export const nameField = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b11";
export const priceField = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b12";
export const dateField = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b13";
export const insuredField = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b14";
export const rowId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b20";

export const inventoryFields: Field[] = [
  { id: nameField, name: "Name", kind: "text" },
  { id: priceField, name: "Price", kind: "decimal" },
  { id: dateField, name: "Bought", kind: "date" },
  { id: insuredField, name: "Insured", kind: "boolean" },
];

export const inventory: Table = {
  id: tableId,
  title: "Inventory",
  revision: 4,
  role: "owner",
  fields: inventoryFields,
};

export const drill: Row = {
  id: rowId,
  revision: 1,
  cells: {
    [nameField]: { kind: "text", value: "Drill" },
    [priceField]: { kind: "decimal", value: "12.30" },
    [dateField]: { kind: "date", value: "2027-01-05" },
    [insuredField]: { kind: "boolean", value: true },
  },
};

export function problem(
  status: number,
  type: string,
  title: string,
  detail?: string,
): Response {
  return Response.json(
    { type, title, status, ...(detail === undefined ? {} : { detail }) },
    { status, headers: { "Content-Type": "application/problem+json" } },
  );
}

export function refused(status = 403, title = "Forbidden") {
  return problem(
    status,
    status === 404
      ? "urn:stube:problem:not-found"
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

/** The Tables API behind the generated client. */
export class Fake {
  tables: Table[] = [];
  rows = new Map<string, Row[]>();
  denied: number | undefined;
  fail: Response | undefined;
  pageLimit: number | undefined;
  readonly sent: Sent[] = [];
  private nextId = 1;

  static json(body: unknown, status = 200, headers?: HeadersInit) {
    return Response.json(body, {
      status,
      ...(headers === undefined ? {} : { headers }),
    });
  }

  private id() {
    const n = String(this.nextId++).padStart(2, "0");
    return `0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5c${n}`;
  }

  private find(id: string) {
    return this.tables.find((table) => table.id === id);
  }

  private immutable<T>(value: T): T {
    return structuredClone(value);
  }

  private revision(headers: Headers, expected: number) {
    const tag = headers.get("If-Match");
    return tag === JSON.stringify(String(expected));
  }

  private editable(table: Table) {
    return table.role === "owner" || table.role === "editor";
  }

  private write(table: Table, next: Table) {
    const at = this.tables.findIndex((one) => one.id === table.id);
    this.tables.splice(at, 1, next);
    return this.immutable(next);
  }

  fetch = async (input: string, init?: RequestInit): Promise<Response> => {
    await Promise.resolve();
    const url = new URL(input, "https://stube.example");
    const method = (init?.method ?? "GET").toUpperCase();
    const headers = new Headers(init?.headers);
    const body =
      typeof init?.body === "string"
        ? (JSON.parse(init.body) as unknown)
        : undefined;
    this.sent.push({
      method,
      path: url.pathname,
      search: url.searchParams,
      headers,
      body,
    });
    if (this.fail !== undefined) return this.fail.clone();
    if (this.denied !== undefined)
      return refused(
        this.denied,
        this.denied === 404 ? "Not found" : "Access revoked",
      );
    const base = "/api/tables/v1/tables";
    if (url.pathname === base && method === "GET")
      return Fake.json({ items: this.immutable(this.tables) });
    if (url.pathname === base && method === "POST") {
      const { title } = body as { title: string };
      if (!title.trim())
        return problem(
          400,
          "urn:stube:problem:validation",
          "Validation failed",
        );
      const made: Table = {
        id: this.id(),
        title: title.trim(),
        revision: 1,
        role: "owner",
        fields: [],
      };
      this.tables.unshift(made);
      this.rows.set(made.id, []);
      return Fake.json(this.immutable(made), 200, {
        ETag: JSON.stringify(String(made.revision)),
      });
    }
    const at =
      /^\/api\/tables\/v1\/tables\/([^/]+)(?:\/(fields|rows)(?:\/([^/]+))?)?$/.exec(
        url.pathname,
      );
    if (!at) return refused(404, "Not found");
    const table = this.find(at[1] ?? "");
    if (!table) return refused(404, "Not found");
    const [, , area, child] = at;
    const rowPath = (child ?? "").replace(/\/+$/, "");
    if (!area) {
      if (method === "GET") return Fake.json(this.immutable(table));
      if (method === "PATCH") {
        if (table.role !== "owner") return refused(403);
        if (!this.revision(headers, table.revision))
          return problem(
            412,
            "urn:stube:problem:precondition-failed",
            "Precondition failed",
          );
        const { title } = body as { title: string };
        const next = this.write(table, {
          ...table,
          revision: table.revision + 1,
          title: title.trim(),
        });
        return Fake.json(next, 200, {
          ETag: JSON.stringify(String(next.revision)),
        });
      }
      return refused(404, "Not found");
    }
    if (area === "fields" && child === undefined && method === "POST") {
      if (table.role !== "owner") return refused(403);
      if (!this.revision(headers, table.revision))
        return problem(
          412,
          "urn:stube:problem:precondition-failed",
          "Precondition failed",
        );
      const { name, kind } = body as { name: string; kind: FieldKind };
      if (table.fields.some((field) => field.name === name.trim()))
        return problem(
          400,
          "urn:stube:problem:validation",
          "Validation failed",
        );
      const next = this.write(table, {
        ...table,
        revision: table.revision + 1,
        fields: [...table.fields, { id: this.id(), name: name.trim(), kind }],
      });
      return Fake.json(next, 200, {
        ETag: JSON.stringify(String(next.revision)),
      });
    }
    if (area === "fields" && child !== undefined && method === "PATCH") {
      if (table.role !== "owner") return refused(403);
      if (!this.revision(headers, table.revision))
        return problem(
          412,
          "urn:stube:problem:precondition-failed",
          "Precondition failed",
        );
      const { name } = body as { name: string };
      if (
        !table.fields.some((field) => field.id === child) ||
        table.fields.some(
          (field) => field.id !== child && field.name === name.trim(),
        )
      )
        return problem(
          400,
          "urn:stube:problem:validation",
          "Validation failed",
        );
      const next = this.write(table, {
        ...table,
        revision: table.revision + 1,
        fields: table.fields.map((field) =>
          field.id === child ? { ...field, name: name.trim() } : field,
        ),
      });
      return Fake.json(next, 200, {
        ETag: JSON.stringify(String(next.revision)),
      });
    }
    if (area === "rows" && child === undefined) {
      const rows = this.rows.get(table.id) ?? [];
      if (method === "GET") {
        const offset = Number(url.searchParams.get("cursor") ?? 0);
        const limit =
          this.pageLimit ?? Number(url.searchParams.get("limit") ?? 50);
        const items = rows.slice(offset, offset + limit);
        const end = offset + items.length;
        const nextCursor = end < rows.length ? String(end) : null;
        return Fake.json({
          items: this.immutable(items),
          next_cursor: nextCursor,
        });
      }
      if (method === "POST") {
        if (!this.editable(table)) return refused(403);
        const { cells } = body as { cells: Record<string, Cell> };
        const made: Row = { id: this.id(), revision: 1, cells };
        rows.push(made);
        this.rows.set(table.id, rows);
        return Fake.json(this.immutable(made), 200, {
          ETag: JSON.stringify(String(made.revision)),
        });
      }
      return refused(404, "Not found");
    }
    if (area === "rows" && child !== undefined) {
      const rows = this.rows.get(table.id) ?? [];
      const row = rows.find((one) => one.id === rowPath);
      if (!row) return refused(404, "Not found");
      if (method === "GET") return Fake.json(this.immutable(row));
      if (!this.editable(table)) return refused(403);
      if (!this.revision(headers, row.revision))
        return problem(
          412,
          "urn:stube:problem:precondition-failed",
          "Precondition failed",
        );
      if (method === "PATCH") {
        const { cells } = body as { cells: Record<string, Cell | null> };
        const nextCells: Record<string, Cell> = {};
        for (const [key, value] of Object.entries(row.cells))
          if (cells[key] !== null) nextCells[key] = value;
        for (const [key, value] of Object.entries(cells))
          if (value !== null) nextCells[key] = value;
        const next: Row = {
          ...row,
          revision: row.revision + 1,
          cells: nextCells,
        };
        rows.splice(rows.indexOf(row), 1, next);
        this.rows.set(table.id, rows);
        return Fake.json(this.immutable(next), 200, {
          ETag: JSON.stringify(String(next.revision)),
        });
      }
      if (method === "DELETE") {
        rows.splice(rows.indexOf(row), 1);
        this.rows.set(table.id, rows);
        const deleted = { id: row.id, revision: row.revision + 1 };
        return Fake.json(deleted, 200, {
          ETag: JSON.stringify(String(deleted.revision)),
        });
      }
      return refused(404, "Not found");
    }
    return refused(404, "Not found");
  };

  context(route = "/"): TestContext {
    const base = createTestContext({
      session: { locale: "en", timeZone: "UTC" },
      route,
    });
    return Object.defineProperties(Object.create(null) as object, {
      ...Object.getOwnPropertyDescriptors(base),
      api: {
        value: { ...base.api, fetch: this.fetch },
        enumerable: true,
      },
    }) as TestContext;
  }
}
