import { mkdirSync } from "node:fs";
import { chromium, type Browser, type Page } from "playwright";
import { afterAll, beforeAll, expect, it } from "vitest";
import { type Backend, startBackend } from "./backend.ts";
import { openFilesHost } from "./files-host.ts";
import { at, forward, openShell, readLive, rest, tool } from "./live.ts";
import { workflowsAsset, workflowsHost } from "./workflows-host.ts";

/**
 * A pantry rule across the real web pages, Hub's host page, REST and MCP on one server. The
 * second member owns the table and shares it, then ends that access. Runs under
 * `scripts/live-server.py` with `STUBE_LIVE_HOST=localhost`, `STUBE_LIVE_MEMBERS=2` and
 * `STUBE_LIVE_WORKFLOWS=1`, and is skipped without it. Set `WORKFLOWS_LIVE_SHOTS=<dir>` for
 * screenshots.
 */
const live = readLive();
const SHOTS = process.env["WORKFLOWS_LIVE_SHOTS"];
const COMPACT = { width: 390, height: 844, hasTouch: true };
const SCOPES = ["tables:read", "tables:write", "tasks:read", "tasks:write", "workflows:read", "workflows:write"];
const TABLES = "/api/tables/v1/tables";
const RULES = "/api/workflows/v1/rules";
const STOPPED = "You can no longer see the table or list of this rule.";
const liveEnabled =
  live !== undefined && live.other !== undefined &&
  process.env["STUBE_LIVE_HOST"] !== undefined && process.env["STUBE_LIVE_WORKFLOWS"] === "1";
const local = (id: string): string => id.slice(-36);
const press = (page: Page, name: string): Promise<void> => page.getByRole("button", { name, exact: true }).click();
const heading = (page: Page, name: string): Promise<void> =>
  page.getByRole("heading", { name, level: 1 }).waitFor();
const option = (page: Page, name: string): Promise<void> => page.getByRole("option", { name, exact: true }).click();
const choose = async (page: Page, label: string, value: string): Promise<void> => {
  await page.getByRole("combobox", { name: label }).click();
  await option(page, value);
};
const ruleItem = (page: Page, text: string) =>
  page.getByRole("list", { name: "Your rules" }).getByRole("listitem").filter({ hasText: text });
const refresh = (page: Page): Promise<void> =>
  page.evaluate(() => { document.dispatchEvent(new Event("visibilitychange")); });

if (SHOTS) mkdirSync(SHOTS, { recursive: true });
let browser: Browser;
beforeAll(async () => { if (liveEnabled) browser = await chromium.launch(); });
afterAll(() => browser?.close());
async function shot(page: Page, name: string): Promise<void> {
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/${name}`, animations: "disabled" });
}

it.skipIf(!liveEnabled)("web_and_hub_show_the_same_pantry_rule", async () => {
  const owner = live!;
  const other = owner.other!;
  for (const [who, person] of [["owner", owner], ["other", other]] as const) {
    expect(person.session.scopes, `${who} web session`).toEqual(expect.arrayContaining(SCOPES));
    expect(person.hub.scope.split(" "), `${who} Hub token`).toEqual(expect.arrayContaining(SCOPES));
    expect(person.agent.scope.split(" "), `${who} MCP token`).toEqual(expect.arrayContaining(SCOPES));
  }
  const modules = await rest(live, owner, "GET", "/api/v1/household/modules");
  for (const id of ["tables", "tasks", "workflows"])
    expect(modules.items.find((item: { id: string }) => item.id === id)?.enabled, id).toBe(true);

  // Robin owns the table and lets Alex edit it. Alex has a shared shopping list.
  let table = await rest(live, other, "POST", TABLES, { title: "Pantry" });
  const fields: Record<string, string> = {};
  for (const [name, kind] of [["Name", "text"], ["Stock", "decimal"], ["Minimum", "decimal"]] as const) {
    table = await rest(live, other, "POST", `${TABLES}/${table.id}/fields`, { name, kind }, { "if-match": `"${table.revision}"` });
    fields[name] = table.fields.find((field: { name: string }) => field.name === name).id;
  }
  const row = await rest(live, other, "POST", `${TABLES}/${table.id}/rows`, {
    cells: {
      [fields.Name!]: { kind: "text", value: "Milk" },
      [fields.Stock!]: { kind: "decimal", value: "5" },
      [fields.Minimum!]: { kind: "decimal", value: "2" },
    },
  });
  table = await rest(live, other, "PUT", `${TABLES}/${table.id}/members/${owner.session.account_id}`, { role: "editor" }, { "if-match": `"${table.revision}"` });
  const list = await rest(live, owner, "POST", "/api/tasks/v1/lists", { name: "Pantry shopping", kind: "shared" });

  const shells: Array<{ close: () => Promise<void>; errors: string[] }> = [];
  const open = async (person: typeof owner, path = "/") => {
    const shell = await openShell(browser, live, person, path);
    shells.push(shell);
    return shell;
  };
  let backend: Backend | undefined;
  let hub: Page | undefined;
  try {
    // 1. Alex opens Workflows from the launcher and sets up the rule on the real page.
    const page = (await open(owner)).page;
    await page.getByRole("list", { name: "Apps" }).getByRole("button", { name: "Workflows", exact: true }).click();
    await heading(page, "Workflows");
    await press(page, "New rule");
    await heading(page, "Set up a rule");
    await page.getByRole("radio", { name: "Pantry", exact: true }).check();
    await choose(page, "Row", "Milk");
    await choose(page, "Stock field", "Stock");
    await choose(page, "Minimum field", "Minimum");
    await page.getByRole("radio", { name: "Pantry shopping" }).check();
    await page.getByText("When Stock of Milk falls below Minimum (now 5, minimum 2)").waitFor();
    await page.getByText("Milk is added to Pantry shopping.").waitFor();
    await shot(page, "1-editor.png");
    await press(page, "Turn on rule");
    await heading(page, "Workflows");
    const milk = ruleItem(page, "Milk");
    await milk.getByText("On", { exact: true }).waitFor();
    await shot(page, "1-rule-on.png");
    const rule = (await rest(live, owner, "GET", RULES)).items.find((one: { label?: string }) => one.label === "Milk");
    expect(rule).toMatchObject({
      enabled: true, available: true,
      collection_id: `stube:tables:collection:${table.id}`,
      row_id: `stube:tables:record:${row.id}`,
      stock_field_id: `stube:tables:field:${fields.Stock}`,
      minimum_field_id: `stube:tables:field:${fields.Minimum}`,
      list_id: `stube:tasks:list:${list.id}`,
    });
    const ruleId = rule.id as string;

    // 2. Alex lowers stock in the real Tables page. The worker adds the item; Tasks and
    // history show it.
    const tables = await open(owner, "/app/tables");
    await heading(tables.page, "Tables");
    await press(tables.page, "Pantry");
    await press(tables.page, "Open row Milk");
    const rowDialog = tables.page.getByRole("dialog", { name: "Row details" });
    await rowDialog.getByLabel("Stock").fill("1");
    await rowDialog.getByRole("button", { name: "Save", exact: true }).click();
    await rowDialog.waitFor({ state: "hidden" });
    const runsAt = `${RULES}/${local(ruleId)}/runs`;
    await expect.poll(async () => (await rest(live, owner, "GET", runsAt)).items[0]?.status as string | undefined, { timeout: 30_000 }).toBe("succeeded");
    const run = (await rest(live, owner, "GET", runsAt)).items[0];
    expect(run).toMatchObject({ available: true, status: "succeeded", reason: null, uncertain: false, can_retry: false });
    const tasks = await open(owner, "/app/tasks");
    await press(tasks.page, "Pantry shopping");
    await tasks.page.getByText("Milk", { exact: true }).waitFor();
    await shot(tasks.page, "2-tasks.png");
    await press(page, "More actions for Milk");
    await page.getByRole("menuitem", { name: "History", exact: true }).click();
    await page.getByRole("heading", { name: "History" }).waitFor();
    await page.getByText("Added to the list.", { exact: true }).waitFor();
    await shot(page, "2-history.png");
    await press(page, "Back");
    await heading(page, "Workflows");

    // 3. Hub's host page with the real bundle shows the same rule and run, and turns it off.
    backend = await startBackend({
      hostPage: workflowsHost(),
      api: (request) => workflowsAsset(request.path) ?? forward(live, owner)(request),
    });
    const hubHost = await openFilesHost(browser, backend, COMPACT);
    hub = hubHost.page;
    await heading(hub, "Workflows");
    await ruleItem(hub, "Milk").getByText("On", { exact: true }).waitFor();
    await press(hub, "More actions for Milk");
    await hub.getByRole("menuitem", { name: "History", exact: true }).click();
    await hub.getByRole("heading", { name: "History" }).waitFor();
    await hub.getByText("Added to the list.", { exact: true }).waitFor();
    await shot(hub, "3-hub-history.png");
    await press(hub, "Back");
    await heading(hub, "Workflows");
    await press(hub, "Turn off");
    await hub.getByText("Off", { exact: true }).waitFor();
    await shot(hub, "3-hub-off.png");
    expect(hubHost.errors).toEqual([]);
    await refresh(page);
    await milk.getByText("Off", { exact: true }).waitFor();

    // 4. REST and MCP read the same rule state and run.
    const restRule = await rest(live, owner, "GET", `${RULES}/${local(ruleId)}`);
    expect(await tool(live, owner, "workflows_get", { id: local(ruleId) })).toEqual(restRule);
    expect(restRule).toMatchObject({ id: ruleId, enabled: false, available: true, label: "Milk" });
    const restRun = await rest(live, owner, "GET", `/api/workflows/v1/runs/${local(run.id)}`);
    expect(await tool(live, owner, "workflows_get_run", { id: local(run.id) })).toEqual(restRun);
    expect(restRun).toMatchObject({ id: run.id, rule_id: ruleId, available: true, status: "succeeded", reason: null });
    expect(await tool(live, owner, "workflows_list_runs", { rule_id: local(ruleId) })).toEqual(await rest(live, owner, "GET", runsAt));

    // 5. Robin sees no rule of Alex's, and Alex's rule link shows nothing of it.
    const robin = await open(other, "/app/workflows");
    await heading(robin.page, "Workflows");
    await robin.page.getByText("No rules yet", { exact: true }).waitFor();
    expect(await ruleItem(robin.page, "Milk").count()).toBe(0);
    await robin.page.goto(at(live, `/app/workflows/rule/${local(ruleId)}/history`));
    await heading(robin.page, "Workflows");
    await robin.page.getByText(STOPPED, { exact: true }).first().waitFor();
    expect(await robin.page.locator("body").innerText()).not.toMatch(/Milk|Pantry/);
    expect(await robin.page.getByText("Added to the list.").count()).toBe(0);

    // 6. Robin ends Alex's table access. The rule page hides label and names.
    const current = await rest(live, other, "GET", `${TABLES}/${table.id}`);
    await rest(live, other, "DELETE", `${TABLES}/${table.id}/members/${owner.session.account_id}`, undefined, { "if-match": `"${current.revision}"` });
    await refresh(page);
    const stopped = ruleItem(page, STOPPED).first();
    await stopped.waitFor();
    expect(await stopped.innerText()).toContain(STOPPED);
    expect(await stopped.innerText()).not.toMatch(/Milk|Pantry/);
    expect(await page.getByText(STOPPED, { exact: true }).count()).toBe(1);
    expect(await page.locator("body").innerText()).not.toMatch(/Milk|Pantry/);
    expect(await page.getByRole("button", { name: "Turn on" }).count()).toBe(0);
    await shot(page, "6-stopped.png");
    for (const shell of shells) expect(shell.errors).toEqual([]);
  } finally {
    await hub?.close();
    await backend?.close();
    for (const shell of shells) await shell.close();
  }
}, 240_000);
