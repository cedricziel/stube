import "../../../../../web/packages/tokens/dist/tokens.css";
import { createTestContext, type TestContext } from "@stube/sdk/testing";
import {
  fireEvent,
  type BoundFunctions,
  type queries,
} from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import type { components } from "@stube/sdk/openapi";

export type Schema = components["schemas"];
export type Table = Schema["HouseholdTable"];
export type Field = Schema["TableField"];
export type FieldKind = Schema["TableFieldKind"];
export type Row = Schema["TableRow"];
export type Cell = Schema["TableCell"];
export type Member = Schema["HouseholdMember"];
export type TableMember = Schema["TableMember"];
export type TableGrantRole = Schema["TableGrantRole"];
export type HouseholdApp = Schema["HouseholdApp"];

export const tableId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";
export const nameField = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b11";
export const priceField = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b12";
export const dateField = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b13";
export const insuredField = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b14";
export const rowId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b20";
export const selfAccount =
  "stube:core:account:00000000-0000-7000-8000-000000000001";
export const graceAccount =
  "stube:core:account:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b30";
export const heidiAccount =
  "stube:core:account:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b31";

export function memberOf(
  id: string,
  display_name: string,
  username: string,
  role = "member",
): Member {
  return { id, display_name, username, email: null, role };
}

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
  members: Member[] = [];
  grants = new Map<string, TableMember[]>();
  apps: HouseholdApp[] = [];
  denied: number | undefined;
  fail: Response | undefined;
  archive: Response | (() => Response | Promise<Response>) | undefined;
  pageLimit: number | undefined;
  readonly sent: Sent[] = [];
  private nextId = 1;
  private nextAppId = 1;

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

  private appId() {
    const n = String(this.nextAppId++).padStart(2, "0");
    return `stube:tables:app:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b${n}`;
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
    if (url.pathname === "/api/v1/household/members" && method === "GET")
      return Fake.json({
        items: this.immutable(this.members),
        next_cursor: null,
      });
    const appAt = /^\/api\/tables\/v1\/apps(?:\/([^/]+))?$/.exec(url.pathname);
    if (appAt) {
      const local = appAt[1];
      if (local === undefined) {
        if (method === "GET") {
          const items = [...this.apps]
            .sort((a, b) => a.id.localeCompare(b.id))
            .filter((app) => this.find(app.table_id) !== undefined)
            .map(({ id, name, icon }) => ({ id, name, icon }));
          return Fake.json({ items });
        }
        if (method === "POST") {
          const { table_id, name, icon } = body as {
            table_id: string;
            name: string;
            icon: string;
          };
          const table = this.find(table_id);
          if (!table) return refused(404, "Not found");
          if (table.role !== "owner") return refused(403);
          const trimmed = name.trim();
          const length = Array.from(trimmed).length;
          if (length === 0 || length > 80 || /\p{Cc}/u.test(trimmed) || !icon)
            return problem(
              400,
              "urn:stube:problem:validation",
              "Validation failed",
            );
          if (this.apps.some((app) => app.table_id === table_id))
            return problem(409, "urn:stube:problem:conflict", "Conflict");
          const made: HouseholdApp = {
            id: this.appId(),
            table_id,
            name: trimmed,
            icon,
          };
          this.apps.push(made);
          return Fake.json(this.immutable(made));
        }
        return refused(404, "Not found");
      }
      const index = this.apps.findIndex((app) => app.id.slice(-36) === local);
      if (index < 0) return refused(404, "Not found");
      const found = this.apps[index];
      if (!found) return refused(404, "Not found");
      const table = this.find(found.table_id);
      if (!table) return refused(404, "Not found");
      if (method === "GET") return Fake.json(this.immutable(found));
      if (method === "DELETE") {
        if (table.role !== "owner") return refused(403);
        this.apps.splice(index, 1);
        return Fake.json(this.immutable(found));
      }
      return refused(404, "Not found");
    }
    const base = "/api/tables/v1/tables";
    if (url.pathname === base && method === "GET")
      return Fake.json({ items: this.immutable(this.tables) });
    const exportAt = /^\/api\/tables\/v1\/tables\/([^/]+)\/export$/.exec(
      url.pathname,
    );
    if (exportAt) {
      if (method !== "GET") return refused(404, "Not found");
      const exported = this.find(exportAt[1] ?? "");
      if (!exported) return refused(404, "Not found");
      const answer = this.archive;
      if (typeof answer === "function") return answer();
      if (answer !== undefined) return answer.clone();
      return new Response(new Uint8Array([0x50, 0x4b, 0x03, 0x04]), {
        headers: { "Content-Type": "application/zip" },
      });
    }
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
    const memberAt =
      /^\/api\/tables\/v1\/tables\/([^/]+)\/members(?:\/([^/]+))?$/.exec(
        url.pathname,
      );
    if (memberAt) {
      const memberTable = this.find(memberAt[1] ?? "");
      if (!memberTable) return refused(404, "Not found");
      if (memberTable.role !== "owner") return refused(403);
      if (memberAt[2] === undefined) {
        if (method !== "GET") return refused(404, "Not found");
        const list = [...(this.grants.get(memberTable.id) ?? [])].sort((a, b) =>
          a.account_id.localeCompare(b.account_id),
        );
        return Fake.json({ items: this.immutable(list) });
      }
      if (method !== "PUT" && method !== "DELETE")
        return refused(404, "Not found");
      if (!this.revision(headers, memberTable.revision))
        return problem(
          412,
          "urn:stube:problem:precondition-failed",
          "Precondition failed",
        );
      const account = decodeURIComponent(memberAt[2]);
      if (
        account === selfAccount ||
        !this.members.some((m) => m.id === account)
      )
        return problem(
          400,
          "urn:stube:problem:validation",
          "Validation failed",
        );
      let nextGrants = (this.grants.get(memberTable.id) ?? []).filter(
        (grant) => grant.account_id !== account,
      );
      if (method === "PUT") {
        const { role } = body as { role: unknown };
        if (role !== "reader" && role !== "editor")
          return problem(
            400,
            "urn:stube:problem:validation",
            "Validation failed",
          );
        const grant: TableMember = { account_id: account, role };
        nextGrants = [...nextGrants, grant].sort((a, b) =>
          a.account_id.localeCompare(b.account_id),
        );
      }
      this.grants.set(memberTable.id, nextGrants);
      const nextTable = this.write(memberTable, {
        ...memberTable,
        revision: memberTable.revision + 1,
      });
      return Fake.json(nextTable, 200, {
        ETag: JSON.stringify(String(nextTable.revision)),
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

  context(route = "/", locale = "en"): TestContext {
    const base = createTestContext({
      session: { locale, timeZone: "UTC" },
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

/** Chooses `name` behind "More actions". */
export async function choose(
  view: BoundFunctions<typeof queries>,
  name: string,
): Promise<void> {
  await userEvent.click(
    await view.findByRole("button", {
      name: /^(More actions|Weitere Aktionen)$/,
    }),
  );
  await userEvent.click(await view.findByRole("menuitem", { name }));
}

/** Refreshes while a dialog is in front, where no pointer gets to the menu. */
export async function refreshBehind(
  view: BoundFunctions<typeof queries>,
): Promise<void> {
  await fireEvent.click(
    view.getByRole("menuitem", { name: "Refresh", hidden: true }),
  );
}
