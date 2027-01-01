import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { expect, it } from "vitest";

/**
 * One private inventory across two people, REST and MCP on a real server. Runs under
 * `scripts/live-server.py` with `STUBE_LIVE_HOST=localhost`, `STUBE_LIVE_MEMBERS=2` and
 * `STUBE_LIVE_TABLES=1`, and is skipped without it.
 */
interface Person {
  readonly session: {
    readonly account_id: string;
    readonly household_id: string;
    readonly display_name: string;
    readonly role: string;
    readonly scopes: readonly string[];
    readonly csrf_token: string;
  };
  readonly cookies: Record<string, string>;
  readonly hub: { readonly access_token: string; readonly scope: string };
  readonly agent: { readonly access_token: string; readonly scope: string };
}
interface Live extends Person {
  readonly origin: string;
  readonly other?: Person;
}
const file = process.env["STUBE_LIVE"];
const live = file ? (JSON.parse(readFileSync(file, "utf8")) as Live) : undefined;
const ROOT = new URL("../../../../../", import.meta.url).pathname;
const TABLES = "/api/tables/v1/tables";
const TABLES_SCOPES = ["tables:read", "tables:write"];
const NOT_FOUND = "urn:stube:problem:not-found";
const FORBIDDEN = "urn:stube:problem:forbidden";

const at = (path: string): string => `${live?.origin ?? ""}${path}`;
/** Chooses `name` behind "More actions" of the open table. */
async function choose(page: Page, name: string): Promise<void> {
  await page.getByRole("button", { name: "More actions", exact: true }).click();
  await page.getByRole("menuitem", { name, exact: true }).click();
}
const delay = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));
const secretFree = (text: string): string =>
  text
    .replace(/Bearer [A-Za-z0-9._~+-]+/gi, "Bearer [redacted]")
    .replace(/https?:\/\/\S+/g, "[url]")
    .replace(/"(?:access_token|refresh_token|csrf_token|cookies)"\s*:\s*[^,}\n]+/g, '"secret":"[redacted]"');

type FlutterEnd =
  | { exited: { code: number | null; signal: NodeJS.Signals | null } }
  | { error: string };

function watchFlutter(child: ReturnType<typeof spawn>): { end: () => FlutterEnd | undefined; finished: Promise<FlutterEnd> } {
  let end: FlutterEnd | undefined;
  const finished = new Promise<FlutterEnd>((resolve) => {
    const settle = (value: FlutterEnd): void => {
      if (end) return;
      end = value;
      resolve(value);
    };
    child.once("error", (error) => settle({ error: `Flutter Hub test could not start: ${secretFree(error.message)}` }));
    child.once("exit", (code, signal) => settle({ exited: { code, signal } }));
  });
  return { end: () => end, finished };
}

/** The API with a member's Hub token. */
const hub = (person: Person, method: string, path: string, body?: unknown, headers: Record<string, string> = {}): Promise<Response> =>
  fetch(at(path), {
    method,
    headers: {
      authorization: `Bearer ${person.hub.access_token}`,
      ...(body === undefined ? {} : { "content-type": "application/json" }),
      ...headers,
    },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  });

/** The API with a member's browser session cookie. */
const web = (person: Person, method: string, path: string): Promise<Response> =>
  fetch(at(path), {
    method,
    headers: {
      cookie: Object.entries(person.cookies).map(([name, value]) => `${name}=${value}`).join("; "),
      origin: live?.origin ?? "",
      "sec-fetch-site": "same-origin",
      ...(method === "GET" ? {} : { "x-stube-csrf": person.session.csrf_token }),
    },
  });

/** One REST request, with a fresh retry key for a mutation. */
async function attempt(
  person: Person,
  method: string,
  path: string,
  body?: unknown,
  headers: Record<string, string> = {},
): Promise<{ status: number; body: any }> {
  const mutation = method !== "GET" && method !== "HEAD";
  const response = await hub(person, method, path, body, {
    ...(mutation ? { "idempotency-key": `"${randomUUID()}"` } : {}),
    ...headers,
  });
  const text = await response.text();
  const type = response.headers.get("content-type");
  return { status: response.status, body: type?.includes("json") ? JSON.parse(text) : text };
}

async function rest(
  person: Person,
  method: string,
  path: string,
  body?: unknown,
  headers: Record<string, string> = {},
): Promise<any> {
  const answer = await attempt(person, method, path, body, headers);
  expect(answer.status, `${method} ${path}: ${JSON.stringify(answer.body)}`).toBeLessThan(300);
  return answer.body;
}

function parseRpc(text: string): any {
  const data = text.startsWith("{") ? text : (/^data: ?(\{.*)$/m.exec(text)?.[1] ?? "{}");
  return JSON.parse(data);
}

/** A tool call of the assistant. Returns the result as it came. */
async function call(
  person: Person,
  name: string,
  args: Record<string, unknown>,
  extra: Record<string, unknown> = {},
): Promise<any> {
  const response = await fetch(at("/mcp"), {
    method: "POST",
    headers: {
      authorization: `Bearer ${person.agent.access_token}`,
      "content-type": "application/json",
      accept: "application/json, text/event-stream",
      "mcp-protocol-version": "2026-07-28",
      "mcp-method": "tools/call",
      "mcp-name": name,
    },
    body: JSON.stringify({
      jsonrpc: "2.0",
      id: 1,
      method: "tools/call",
      params: {
        arguments: args,
        name,
        ...extra,
        _meta: {
          "io.modelcontextprotocol/protocolVersion": "2026-07-28",
          "io.modelcontextprotocol/clientCapabilities": { elicitation: { form: {} } },
        },
      },
    }),
  });
  const text = await response.text();
  const { result } = parseRpc(text) as { result?: any };
  expect(result, text).toBeDefined();
  return result;
}

/** Accepts the confirmation a destructive tool asks for before its authorized outcome. */
async function confirmedCall(person: Person, name: string, args: Record<string, unknown>): Promise<any> {
  const first = await call(person, name, args);
  if (first.resultType !== "input_required") return first;
  return call(person, name, args, {
    requestState: first.requestState,
    inputResponses: { confirm: { action: "accept", content: { confirm: true } } },
  });
}

async function tool(person: Person, name: string, args: Record<string, unknown>): Promise<any> {
  const result = await call(person, name, args);
  expect(result.isError ?? false, JSON.stringify(result)).toBe(false);
  return result.structuredContent;
}

const toolProblem = (result: any): any => result?._meta?.["dev.stube/problem"];

/** `resources/read` of an assistant, as the MCP host receives it. */
async function resource(person: Person, uri: string): Promise<any> {
  const response = await fetch(at("/mcp"), {
    method: "POST",
    headers: {
      authorization: `Bearer ${person.agent.access_token}`,
      "content-type": "application/json",
      accept: "application/json, text/event-stream",
      "mcp-protocol-version": "2026-07-28",
      "mcp-method": "resources/read",
      "mcp-name": uri,
    },
    body: JSON.stringify({
      jsonrpc: "2.0",
      id: 1,
      method: "resources/read",
      params: {
        uri,
        _meta: {
          "io.modelcontextprotocol/protocolVersion": "2026-07-28",
          "io.modelcontextprotocol/clientCapabilities": {},
        },
      },
    }),
  });
  expect(response.status).toBe(200);
  return parseRpc(await response.text());
}

const collectionUri = (id: string): string => `stube:tables:collection:${id}`;

/** Opens the owner's real web shell on the live server and its Tables app. */
async function openOwnerTables(browser: Browser, owner: Person): Promise<{ page: Page; errors: string[]; close: () => Promise<void> }> {
  const context = await browser.newContext({ viewport: { width: 1100, height: 900 } });
  const url = (live?.origin ?? "").replace("http:", "https:");
  await context.addCookies(Object.entries(owner.cookies).map(([name, value]) => ({ name, value, url, secure: true })));
  const page = await context.newPage();
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(live?.origin ?? "");
  await page.getByRole("list", { name: "Apps" }).getByRole("button", { name: "Tables", exact: true }).click();
  await page.getByRole("button", { name: "New table", exact: true }).waitFor();
  return { page, errors, close: () => context.close() };
}

async function addColumn(page: Page, name: string, kind: string, first: boolean): Promise<void> {
  if (first) {
    await page.getByRole("button", { name: "Add column", exact: true }).click();
  } else {
    const columns = page.getByRole("button", { name: "Columns", exact: true });
    if ((await columns.getAttribute("aria-expanded")) !== "true") await columns.click();
    await page.getByRole("button", { name: "Add column", exact: true }).click();
  }
  const add = page.getByRole("dialog", { name: "Add column" });
  await add.getByLabel("Column name").fill(name);
  await add.getByRole("combobox", { name: "Type" }).click();
  await page.getByRole("option", { name: kind, exact: true }).click();
  await add.getByRole("button", { name: "Add", exact: true }).click();
  await add.waitFor({ state: "hidden" });
}

async function shareDialog(page: Page, title: string): Promise<ReturnType<Page["getByRole"]>> {
  await choose(page, "Share");
  const share = page.getByRole("dialog", { name: `Share “${title}”` });
  await share.waitFor();
  return share;
}

function fieldIds(table: any): Record<string, string> {
  return Object.fromEntries(
    (table.fields as Array<{ id: string; name: string }>).map((field) => [field.name, field.id]),
  );
}

async function expectToolProblem(person: Person, name: string, args: Record<string, unknown>, status: number, type: string): Promise<any> {
  const result = await confirmedCall(person, name, args);
  expect(result.isError, `${name}: ${JSON.stringify(result)}`).toBe(true);
  const problem = toolProblem(result);
  expect(problem).toMatchObject({ status, type });
  return problem;
}

it.skipIf(process.env["STUBE_LIVE_TABLES"] !== "1" || !live?.other)("web_owner_hub_editor_inventory_round_trip", async () => {
  const owner = live!;
  const editor = live!.other!;

  // STUBE_LIVE_TABLES=1: both members' web session, Hub token and MCP token carry Tables scopes.
  for (const [member, person] of [["owner", owner], ["editor", editor]] as const) {
    expect(person.session.scopes, `${member} web session`).toEqual(expect.arrayContaining(TABLES_SCOPES));
    expect(person.hub.scope.split(" "), `${member} Hub token`).toEqual(expect.arrayContaining(TABLES_SCOPES));
    expect(person.agent.scope.split(" "), `${member} MCP token`).toEqual(expect.arrayContaining(TABLES_SCOPES));
  }

  // scripts/live-server.py enables Tables through the owner's admin route before signing in.
  const modules = await rest(owner, "GET", "/api/v1/household/modules");
  expect(modules.items.find((item: { id: string }) => item.id === "tables")?.enabled).toBe(true);

  // Both people reach the real Tables REST and MCP surfaces with their own credentials.
  for (const [member, person] of [["owner", owner], ["editor", editor]] as const) {
    const listed = await rest(person, "GET", TABLES);
    expect(Array.isArray(listed.items), `${member} tables items`).toBe(true);
    expect(await tool(person, "tables_list", {}), `${member} tables_list`).toEqual(listed);
    const page = await web(person, "GET", TABLES);
    expect(page.status, `${member} browser tables list`).toBe(200);
  }

  const browser = await chromium.launch();
  let ownerSession: Awaited<ReturnType<typeof openOwnerTables>> | undefined;
  let signals: string | undefined;
  let child: ReturnType<typeof spawn> | undefined;
  try {
    const session = await openOwnerTables(browser, owner);
    ownerSession = session;
    const { page } = session;
    // The owner builds the inventory in the real web UI: create, rename, columns and an editor grant.
    await page.getByRole("button", { name: "New table", exact: true }).click();
    const create = page.getByRole("dialog", { name: "New table" });
    await create.getByLabel("Table name").fill("Inventory");
    await create.getByRole("button", { name: "Create table", exact: true }).click();
    await page.getByRole("heading", { name: "Inventory", exact: true }).waitFor();

    await choose(page, "Rename table");
    const rename = page.getByRole("dialog", { name: "Rename table" });
    await rename.getByLabel("Table name").fill("Household inventory");
    await rename.getByRole("button", { name: "Save", exact: true }).click();
    await page.getByRole("heading", { name: "Household inventory", exact: true }).waitFor();

    const columns = [
      ["Name", "Text"],
      ["Price", "Decimal"],
      ["Bought", "Date"],
      ["Insured", "Boolean"],
      ["Location", "Text"],
    ] as const;
    for (const [index, [name, kind]] of columns.entries()) await addColumn(page, name, kind, index === 0);

    const share = await shareDialog(page, "Household inventory");
    await share.getByText("Only you can see this table.").waitFor();
    await share.getByRole("combobox", { name: "Person" }).click();
    await page.getByRole("option", { name: "Robin", exact: true }).click();
    await share.getByRole("combobox", { name: "Access", exact: true }).click();
    await page.getByRole("option", { name: "Editor", exact: true }).click();
    await share.getByRole("button", { name: "Share", exact: true }).click();
    const access = share.getByRole("combobox", { name: "Access for Robin" });
    await access.waitFor();
    await expect.poll(() => access.innerText()).toContain("Editor");
    await share.getByRole("button", { name: "Done", exact: true }).click();
    await share.waitFor({ state: "hidden" });

    const created = await rest(owner, "GET", TABLES);
    const table = created.items.find((item: { title: string }) => item.title === "Household inventory");
    expect(table, "owner-created inventory is missing from REST").toBeDefined();
    const tableId = table.id as string;
    let schema = await rest(owner, "GET", `${TABLES}/${tableId}`);
    expect(schema.fields.map((field: { name: string; kind: string }) => [field.name, field.kind])).toEqual(columns.map(([name, kind]) => [name, kind.toLowerCase()]));
    expect(await tool(owner, "tables_get", { id: tableId })).toEqual(schema);
    const editorView = await rest(editor, "GET", `${TABLES}/${tableId}`);
    expect(editorView.role).toBe("editor");
    expect(editorView.fields).toEqual(schema.fields);
    const members = await rest(owner, "GET", `${TABLES}/${tableId}/members`);
    expect(members.items).toEqual([{ account_id: editor.session.account_id, role: "editor" }]);
    expect(await tool(owner, "tables_list_members", { id: tableId })).toEqual(members);

    // The mounted Flutter TablesModule runs as Robin with Robin's Hub token on this same server.
    signals = mkdtempSync(join(tmpdir(), "stube-tables-hub-"));
    let childOutput = "";
    child = spawn("flutter", ["test", "test/tables_live_test.dart"], {
      cwd: join(ROOT, "clients/apps/general"),
      env: { ...process.env, STUBE_TABLES_HUB_SIGNALS: signals },
      stdio: ["ignore", "pipe", "pipe"],
    });
    const flutter = watchFlutter(child);
    child.stdout?.on("data", (chunk: Buffer) => (childOutput += chunk.toString()));
    child.stderr?.on("data", (chunk: Buffer) => (childOutput += chunk.toString()));
    const signalFlutter = (name: string): void => writeFileSync(join(signals!, name), "go");
    const waitFlutter = async (name: string, timeoutMs = 60_000): Promise<void> => {
      const started = Date.now();
      while (!existsSync(join(signals!, name))) {
        const end = flutter.end();
        if (end && "error" in end) throw new Error(`${end.error} before ${name}:\n${secretFree(childOutput)}`);
        if (end) throw new Error(`Flutter Hub test exited (${String(end.exited.code ?? end.exited.signal)}) before ${name}:\n${secretFree(childOutput)}`);
        if (Date.now() - started > timeoutMs) throw new Error(`Timed out waiting for Hub ${name}:\n${secretFree(childOutput)}`);
        await delay(50);
      }
    };

    await waitFlutter("hub-added");
    const withRow = await rest(editor, "GET", `${TABLES}/${tableId}/rows`);
    expect(withRow.items, "Hub-added Drill row is missing").toHaveLength(1);
    const drillId = withRow.items[0].id as string;
    let ids = fieldIds(schema);
    const priceId = ids["Price"]!;
    expect(withRow.items[0].cells[ids["Name"]!]).toEqual({ kind: "text", value: "Drill" });
    expect(withRow.items[0].cells[ids["Price"]!]).toEqual({ kind: "decimal", value: "12.30" });
    expect(withRow.items[0].cells[ids["Bought"]!]).toEqual({ kind: "date", value: "2027-01-05" });
    expect(withRow.items[0].cells[ids["Insured"]!]).toEqual({ kind: "boolean", value: true });
    expect(withRow.items[0].cells[ids["Location"]!]).toEqual({ kind: "text", value: "Garage" });
    expect(await tool(editor, "tables_list_rows", { id: tableId })).toEqual(withRow);

    // The owner sees the row in web, renames the populated decimal column, edits price and clears Bought.
    await choose(page, "Refresh");
    await page.getByRole("cell", { name: "Drill", exact: true }).waitFor();
    const columnsButton = page.getByRole("button", { name: "Columns", exact: true });
    if ((await columnsButton.getAttribute("aria-expanded")) !== "true") await columnsButton.click();
    await page.getByRole("button", { name: "Rename Price", exact: true }).click();
    const renameField = page.getByRole("dialog", { name: "Rename column" });
    await renameField.getByLabel("Column name").fill("Cost");
    await renameField.getByRole("button", { name: "Save", exact: true }).click();
    await renameField.waitFor({ state: "hidden" });
    await page.getByRole("columnheader", { name: "Cost", exact: true }).waitFor();
    schema = await rest(owner, "GET", `${TABLES}/${tableId}`);
    ids = fieldIds(schema);
    expect(ids["Cost"], "renaming Price keeps its field ID").toBe(priceId);
    const renamedRows = await rest(editor, "GET", `${TABLES}/${tableId}/rows`);
    const renamedDrill = renamedRows.items.find((row: any) => row.id === drillId);
    expect(renamedDrill, "Drill is missing after rename").toBeDefined();
    expect(renamedDrill!.cells[ids["Cost"]!]).toEqual({ kind: "decimal", value: "12.30" });

    await page.getByRole("button", { name: "Open row Drill", exact: true }).click();
    const drillDialog = page.getByRole("dialog", { name: "Row details" });
    await drillDialog.getByLabel("Cost").fill("15.50");
    await drillDialog.getByLabel("Bought").fill("");
    await drillDialog.getByRole("button", { name: "Save", exact: true }).click();
    await drillDialog.waitFor({ state: "hidden" });
    await page.getByRole("cell", { name: "15.50", exact: true }).waitFor();

    await page.getByRole("button", { name: "New row", exact: true }).click();
    const sawDialog = page.getByRole("dialog", { name: "New row" });
    await sawDialog.getByLabel("Name").fill("Saw");
    await sawDialog.getByLabel("Cost").fill("100.00");
    await sawDialog.getByLabel("Location").fill("Loft");
    await sawDialog.getByRole("button", { name: "Add row", exact: true }).click();
    await sawDialog.waitFor({ state: "hidden" });
    await page.getByRole("cell", { name: "Saw", exact: true }).waitFor();

    // REST and MCP show the same schema, exact decimals, blank Bought, location filter and numeric sort.
    const editorSchema = await rest(editor, "GET", `${TABLES}/${tableId}`);
    expect(editorSchema).toEqual({ ...schema, role: "editor" });
    const rows = await rest(editor, "GET", `${TABLES}/${tableId}/rows`);
    expect(await tool(editor, "tables_list_rows", { id: tableId })).toEqual(rows);
    expect(await tool(owner, "tables_list_rows", { id: tableId })).toEqual(rows);
    expect(rows.items).toHaveLength(2);
    const byName = new Map<string, any>(rows.items.map((row: any) => [row.cells[ids["Name"]!].value, row]));
    const drill = byName.get("Drill");
    const saw = byName.get("Saw");
    expect(drill.cells[ids["Cost"]!]).toEqual({ kind: "decimal", value: "15.50" });
    expect(drill.cells[ids["Insured"]!]).toEqual({ kind: "boolean", value: true });
    expect(drill.cells[ids["Location"]!]).toEqual({ kind: "text", value: "Garage" });
    expect(Object.hasOwn(drill.cells, ids["Bought"]!), "cleared Bought must stay blank").toBe(false);
    expect(saw.cells[ids["Cost"]!]).toEqual({ kind: "decimal", value: "100.00" });
    expect(saw.cells[ids["Location"]!]).toEqual({ kind: "text", value: "Loft" });
    expect(Object.hasOwn(saw.cells, ids["Bought"]!), "untouched Bought must stay blank").toBe(false);
    const drillRest = await rest(editor, "GET", `${TABLES}/${tableId}/rows/${drill.id}`);
    expect(await tool(editor, "tables_get_row", { id: tableId, row: drill.id })).toEqual(drillRest);
    expect(await tool(owner, "tables_get_row", { id: tableId, row: drill.id })).toEqual(drillRest);

    const filterQuery = new URLSearchParams({
      filter_field: ids["Location"]!,
      filter_kind: "text",
      filter_value: "Garage",
    }).toString();
    const filtered = await rest(editor, "GET", `${TABLES}/${tableId}/rows?${filterQuery}`);
    expect(await tool(editor, "tables_list_rows", { id: tableId, filter_field: ids["Location"]!, filter_kind: "text", filter_value: "Garage" })).toEqual(filtered);
    expect(filtered.items.map((row: any) => row.id)).toEqual([drill.id]);

    const sortQuery = new URLSearchParams({ sort_field: ids["Cost"]!, descending: "true" }).toString();
    const sorted = await rest(editor, "GET", `${TABLES}/${tableId}/rows?${sortQuery}`);
    expect(await tool(editor, "tables_list_rows", { id: tableId, sort_field: ids["Cost"]!, descending: true })).toEqual(sorted);
    expect(sorted.items.map((row: any) => row.cells[ids["Name"]!].value)).toEqual(["Saw", "Drill"]);

    // A visible table still denies an editor's schema and grant changes with 403, on both transports.
    const revision = schema.revision as number;
    const deniedRenameRest = await attempt(editor, "PATCH", `${TABLES}/${tableId}`, { title: "Hijacked" }, { "if-match": `"${revision}"` });
    expect(deniedRenameRest.status).toBe(403);
    expect(deniedRenameRest.body).toMatchObject({ type: FORBIDDEN, status: 403 });
    await expectToolProblem(editor, "tables_rename", { id: tableId, revision, title: "Hijacked", idempotency_key: randomUUID() }, 403, FORBIDDEN);
    const deniedMembersRest = await attempt(editor, "GET", `${TABLES}/${tableId}/members`);
    expect(deniedMembersRest.status).toBe(403);
    expect(deniedMembersRest.body).toMatchObject({ type: FORBIDDEN, status: 403 });
    await expectToolProblem(editor, "tables_list_members", { id: tableId }, 403, FORBIDDEN);
    const deniedShareRest = await attempt(editor, "PUT", `${TABLES}/${tableId}/members/${owner.session.account_id}`, { role: "reader" }, { "if-match": `"${revision}"` });
    expect(deniedShareRest.status).toBe(403);
    expect(deniedShareRest.body).toMatchObject({ type: FORBIDDEN, status: 403 });
    await expectToolProblem(editor, "tables_share", { id: tableId, account: owner.session.account_id, revision, role: "reader", idempotency_key: randomUUID() }, 403, FORBIDDEN);
    expect(await rest(owner, "GET", `${TABLES}/${tableId}`)).toEqual(schema);

    signalFlutter("web-edited");
    await waitFlutter("hub-edit-verified");

    // Deleting Drill in web removes it from REST, MCP and the refreshed Hub grid.
    await page.getByRole("button", { name: "Open row Drill", exact: true }).click();
    const deleteDialog = page.getByRole("dialog", { name: "Row details" });
    await deleteDialog.getByRole("button", { name: "Delete row", exact: true }).click();
    await deleteDialog.getByText("Delete this row? This cannot be undone.").waitFor();
    await deleteDialog.getByRole("button", { name: "Delete", exact: true }).click();
    await deleteDialog.waitFor({ state: "hidden" });
    await page.getByRole("cell", { name: "Drill", exact: true }).waitFor({ state: "detached" });
    const afterDelete = await rest(editor, "GET", `${TABLES}/${tableId}/rows`);
    expect(afterDelete.items.map((row: any) => row.id)).toEqual([saw.id]);
    expect(await tool(editor, "tables_list_rows", { id: tableId })).toEqual(afterDelete);
    const deletedRow = await attempt(editor, "GET", `${TABLES}/${tableId}/rows/${drill.id}`);
    expect(deletedRow.status).toBe(404);
    expect(deletedRow.body).toMatchObject({ type: NOT_FOUND, status: 404 });

    signalFlutter("web-deleted");
    await waitFlutter("hub-delete-verified");

    // Downgrading Robin lets web/REST/MCP refuse writes; the open Hub still tries one and shows 403.
    const shareDown = await shareDialog(page, "Household inventory");
    const accessDown = shareDown.getByRole("combobox", { name: "Access for Robin" });
    await accessDown.waitFor();
    await accessDown.click();
    await page.getByRole("option", { name: "Reader", exact: true }).click();
    await expect.poll(() => shareDown.getByRole("combobox", { name: "Access for Robin" }).innerText()).toContain("Reader");
    await shareDown.getByRole("button", { name: "Done", exact: true }).click();
    await shareDown.waitFor({ state: "hidden" });
    expect((await rest(owner, "GET", `${TABLES}/${tableId}/members`)).items).toEqual([{ account_id: editor.session.account_id, role: "reader" }]);
    const readerWriteRest = await attempt(editor, "POST", `${TABLES}/${tableId}/rows`, { cells: { [ids["Name"]!]: { kind: "text", value: "Unauthorized" } } });
    expect(readerWriteRest.status).toBe(403);
    expect(readerWriteRest.body).toMatchObject({ type: FORBIDDEN, status: 403 });
    await expectToolProblem(editor, "tables_add_row", { id: tableId, cells: { [ids["Name"]!]: { kind: "text", value: "Unauthorized" } }, idempotency_key: randomUUID() }, 403, FORBIDDEN);
    const beforeHubDenial = await rest(owner, "GET", `${TABLES}/${tableId}/rows/${saw.id}`);
    signalFlutter("downgraded");
    await waitFlutter("hub-403-visible");
    expect(await rest(owner, "GET", `${TABLES}/${tableId}/rows/${saw.id}`)).toEqual(beforeHubDenial);
    await waitFlutter("reader-grid-open");

    // Revoking Robin while the reader's Hub grid is open clears it on refresh.
    const shareRevoke = await shareDialog(page, "Household inventory");
    await shareRevoke.getByRole("button", { name: "Remove access for Robin", exact: true }).click();
    await shareRevoke.getByText("Only you can see this table.").waitFor();
    await shareRevoke.getByRole("button", { name: "Done", exact: true }).click();
    await shareRevoke.waitFor({ state: "hidden" });
    expect((await rest(owner, "GET", `${TABLES}/${tableId}/members`)).items).toEqual([]);
    signalFlutter("revoked");
    await waitFlutter("hub-revoke-verified");

    // Revoked access matches a missing ID on REST, MCP tools and MCP resources, with no side effects.
    const missingId = randomUUID();
    const hiddenProblems: Record<string, { rest: any; mcp: any }> = {};
    for (const [name, method, path, body, headers] of [
      ["get", "GET", "", undefined, {}],
      ["rows", "GET", "/rows", undefined, {}],
      ["members", "GET", "/members", undefined, {}],
      ["export", "GET", "/export", undefined, {}],
      ["rename", "PATCH", "", { title: "Hijacked" }, { "if-match": '"1"' }],
      ["add", "POST", "/rows", { cells: { [ids["Name"]!]: { kind: "text", value: "Hidden" } } }, {}],
      ["share", "PUT", `/members/${editor.session.account_id}`, { role: "reader" }, { "if-match": '"1"' }],
      ["revoke", "DELETE", `/members/${editor.session.account_id}`, undefined, { "if-match": '"1"' }],
    ] as const) {
      const revoked = await attempt(editor, method, `${TABLES}/${tableId}${path}`, body, headers);
      const missing = await attempt(editor, method, `${TABLES}/${missingId}${path}`, body, headers);
      expect(revoked, name).toEqual(missing);
      expect(revoked.status, name).toBe(404);
      expect(revoked.body, name).toMatchObject({ type: NOT_FOUND, status: 404 });
      hiddenProblems[name] = { rest: revoked.body, mcp: null };
    }
    const missingTools: Array<[string, string, Record<string, unknown>, (id: string) => Record<string, unknown>]> = [
      ["tables_get", "get", {}, (id) => ({ id })],
      ["tables_list_rows", "rows", {}, (id) => ({ id })],
      ["tables_list_members", "members", {}, (id) => ({ id })],
      ["tables_read", "export", {}, (id) => ({ id })],
      ["tables_rename", "rename", {}, (id) => ({ id, revision: 1, title: "Hijacked", idempotency_key: randomUUID() })],
      ["tables_add_row", "add", {}, (id) => ({ id, cells: { [ids["Name"]!]: { kind: "text", value: "Hidden" } }, idempotency_key: randomUUID() })],
      ["tables_share", "share", {}, (id) => ({ id, account: editor.session.account_id, revision: 1, role: "reader", idempotency_key: randomUUID() })],
      ["tables_revoke", "revoke", {}, (id) => ({ id, account: editor.session.account_id, revision: 1, idempotency_key: randomUUID() })],
    ];
    for (const [name, key, , args] of missingTools) {
      const revokedProblem = await expectToolProblem(editor, name, args(tableId), 404, NOT_FOUND);
      const missingProblem = await expectToolProblem(editor, name, args(missingId), 404, NOT_FOUND);
      expect(revokedProblem, name).toEqual(missingProblem);
      hiddenProblems[key]!.mcp = revokedProblem;
    }
    const missingResource = await resource(editor, collectionUri(missingId));
    expect(missingResource.error, JSON.stringify(missingResource)).toMatchObject({ code: -32602, data: hiddenProblems["get"]!.rest });
    const revokedResource = await resource(editor, collectionUri(tableId));
    expect(revokedResource.error, JSON.stringify(revokedResource)).toEqual(missingResource.error);
    expect((await rest(editor, "GET", TABLES)).items).toEqual([]);
    expect(await tool(editor, "tables_list", {})).toEqual({ items: [] });
    expect(await rest(owner, "GET", TABLES)).toEqual(expect.objectContaining({ items: [expect.objectContaining({ id: tableId })] }));
    expect((await rest(owner, "GET", `${TABLES}/${tableId}/rows`)).items.map((row: any) => row.id)).toEqual([saw.id]);
    await choose(page, "Refresh");
    await page.getByRole("cell", { name: "Saw", exact: true }).waitFor();

    const end = await Promise.race([
      flutter.finished,
      delay(30_000).then(() => undefined),
    ]);
    if (!end) throw new Error(`Flutter Hub test did not end:\n${secretFree(childOutput)}`);
    if ("error" in end) throw new Error(`${end.error}:\n${secretFree(childOutput)}`);
    expect(end.exited.code, secretFree(childOutput)).toBe(0);
    expect(session.errors).toEqual([]);
  } finally {
    try {
      child?.kill();
      if (signals) rmSync(signals, { recursive: true, force: true });
      await ownerSession?.close();
    } finally {
      await browser.close();
    }
  }
}, 240_000);

it("missing flutter executable records a sanitized start failure", async () => {
  const child = spawn("https://user:pass@example.test/flutter", [], { stdio: ["ignore", "pipe", "pipe"] });
  const flutter = watchFlutter(child);
  try {
    const end = await Promise.race([flutter.finished, delay(5_000).then(() => undefined)]);
    if (!end || !("error" in end)) throw new Error(`Expected start failure, got ${String(end)}`);
    expect(end.error).toMatch(/^Flutter Hub test could not start:/);
    expect(end.error).not.toContain("user:pass");
    expect(end.error).not.toMatch(/https?:\/\//);
  } finally {
    child.kill();
  }
});
