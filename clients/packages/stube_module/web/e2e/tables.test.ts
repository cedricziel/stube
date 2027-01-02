import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium, type Browser, type Locator, type Page } from "playwright";
import { expect, test } from "vitest";
import { SESSION, SHELL_DIST, startBackend, type Backend } from "./backend.ts";
import { openFilesHost } from "./files-host.ts";
import { hostScript, renderHostPage } from "./render-host-page.ts";

const shots = process.env["TABLES_SHOTS"];
/** Chooses `name` behind "More actions" of the open table. */
async function choose(page: Page, name: string): Promise<void> {
  await page.getByRole("button", { name: "More actions", exact: true }).click();
  await page.getByRole("menuitem", { name, exact: true }).click();
}

const root = new URL("../../../../../", import.meta.url).pathname;
const dist = join(root, "server/crates/stube-tables/web/dist");
const manifest = join(dist, "stube-bundle.json");
const built = existsSync(manifest) && existsSync(join(SHELL_DIST, "importmap.json"));
const uuid = (n: number): string => `0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`;
const f = { name: uuid(1), price: uuid(2), bought: uuid(3), stock: uuid(4), where: uuid(5) };
const table = {
  id: uuid(20), title: "Household inventory", revision: 3, role: "owner",
  fields: [
    { id: f.name, name: "Name", kind: "text" },
    { id: f.price, name: "Price", kind: "decimal" },
    { id: f.bought, name: "Bought", kind: "date" },
    { id: f.stock, name: "In stock", kind: "boolean" },
    { id: f.where, name: "Location", kind: "text" },
  ],
};
const row = (n: number, name: string, price: string, bought: string, stock: boolean, where: string) => ({
  id: uuid(n), revision: 1,
  cells: {
    [f.name]: { kind: "text", value: name },
    [f.price]: { kind: "decimal", value: price },
    [f.bought]: { kind: "date", value: bought },
    [f.stock]: { kind: "boolean", value: stock },
    [f.where]: { kind: "text", value: where },
  },
});
const rows = [
  row(30, "Drill", "89.90", "2026-11-02", true, "Garage shelf"),
  row(31, "Step ladder", "54.00", "2026-10-18", true, "Hall cupboard"),
  row(32, "Spare keys", "0.00", "2026-09-05", false, "Kitchen drawer"),
];
const COMPACT = { width: 390, height: 844, hasTouch: true };
const WIDE = { width: 1024, height: 768 };
const grace = `stube:core:account:${uuid(101)}`;
const heidi = `stube:core:account:${uuid(102)}`;
const members = [
  { id: SESSION.account_id, username: "sam", display_name: SESSION.display_name, email: null, role: "owner" },
  { id: grace, username: "grace", display_name: "Grace", email: null, role: "member" },
  { id: heidi, username: "heidi", display_name: "Heidi", email: null, role: "member" },
];
const grants = [{ account_id: grace, role: "editor" }];
const archive = Buffer.from("PK\u0003\u0004stube-tables-export");

/** No horizontal scrolling in the module, its dialogs or the page. */
async function expectFits(page: Page, width: number): Promise<void> {
  await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
  const spills = await page.evaluate((viewport) => {
    const root = document.querySelector<HTMLElement>("#module")?.shadowRoot;
    if (!root) return ["module not mounted"];
    const bad = [...root.querySelectorAll<HTMLElement>("*")]
      .filter((el) => {
        const overflow = getComputedStyle(el).overflowX;
        return (overflow === "auto" || overflow === "scroll") && el.scrollWidth > el.clientWidth + 1;
      })
      .map((el) => `${el.tagName.toLowerCase()} ${String(el.scrollWidth)}>${String(el.clientWidth)}`);
    const host = root.querySelector<HTMLElement>(".module");
    if (host && host.scrollWidth > host.clientWidth + 1) bad.push(`module ${String(host.scrollWidth)}>${String(host.clientWidth)}`);
    for (const dialog of root.querySelectorAll<HTMLElement>("dialog[open], [role=dialog]")) {
      const box = dialog.getBoundingClientRect();
      if (box.left < -0.5 || box.right > viewport + 0.5) bad.push(`dialog ${String(box.left)}..${String(box.right)}`);
    }
    return bad;
  }, width);
  expect(spills).toEqual([]);
}

async function openTable(browser: Browser, backend: Backend, size: { width: number; height: number; hasTouch?: boolean }) {
  const { page, posted, errors } = await openFilesHost(browser, backend, size);
  const entry = page.getByRole("button", { name: /Household inventory/ }).or(page.getByRole("link", { name: /Household inventory/ }));
  await entry.first().click();
  await expect.poll(() => posted.filter((m) => m.method === "navigate").at(-1)?.args["path"]).toBe(`/table/${table.id}`);
  const grid = page.getByRole("table", { name: "Household inventory" });
  await grid.waitFor();
  await grid.getByRole("row").filter({ hasText: "Drill" }).first().waitFor();
  return { page, errors, grid };
}

async function openDetail(page: Page, grid: Locator): Promise<Locator> {
  const opener = grid.getByRole("row").filter({ hasText: "Drill" }).getByRole("button").first();
  await opener.waitFor();
  expect(await opener.evaluate((el) => (el.getAttribute("aria-label") ?? el.textContent ?? "").trim())).not.toBe("");
  await opener.focus();
  await page.keyboard.press("Enter");
  const detail = page.getByRole("dialog", { name: /Drill|Row/i })
    .or(page.getByRole("complementary", { name: /Drill|Row/i }))
    .or(page.getByRole("region", { name: /Drill|Row/i }));
  await detail.first().waitFor();
  const panel = detail.first();
  expect(await panel.getByLabel("Name").first().inputValue()).toBe("Drill");
  expect(await panel.getByLabel("Price").first().inputValue()).toBe("89.90");
  expect(await panel.getByLabel("Bought").first().inputValue()).toBe("2026-11-02");
  expect(await panel.getByLabel("In stock").first().isChecked()).toBe(true);
  expect(await panel.getByLabel("Location").first().inputValue()).toBe("Garage shelf");
  await expect.poll(() => panel.evaluate((el) => el.contains((el.getRootNode() as ShadowRoot).activeElement))).toBe(true);
  return panel;
}

test.skipIf(!built)("web_inventory_schema_and_rows", async () => {
  const bundle = JSON.parse(readFileSync(manifest, "utf8")) as { entry: string; css: string[]; contract: string };
  const at = (name: string) => "/ui/modules/tables/" + name;
  const importMap = JSON.parse(readFileSync(join(SHELL_DIST, "importmap.json"), "utf8")) as { imports: Record<string, string> };
  for (const scheme of shots ? (["light", "dark"] as const) : (["light"] as const)) {
    const time = scheme === "light" ? "day" : "evening";
    const backend = await startBackend({
      hostPage: renderHostPage({
        bridge: hostScript(),
        importMap: importMap.imports,
        config: {
          contractVersion: "1.5.0",
          module: { id: "tables", version: "0.1.0" },
          bundle: { entry: at(bundle.entry), css: bundle.css.map(at), contract: bundle.contract },
          route: "/",
          theme: { scheme, contrast: "normal", reducedMotion: true },
        },
      }).html,
      api: ({ method, path }) => {
        for (const asset of [bundle.entry, ...bundle.css])
          if (path === at(asset))
            return { body: readFileSync(join(dist, asset)), type: asset.endsWith(".js") ? "text/javascript" : "text/css" };
        const { pathname } = new URL(path, "http://stube.test");
        if (method !== "GET") return undefined;
        if (pathname === "/api/tables/v1/tables") return { body: { items: [table] } };
        if (pathname === "/api/tables/v1/apps") return { body: { items: [] } };
        if (pathname === "/api/v1/household/members") return { body: { items: members, next_cursor: null } };
        if (pathname === `/api/tables/v1/tables/${table.id}/members`) return { body: { items: grants } };
        if (pathname === `/api/tables/v1/tables/${table.id}`)
          return { headers: { etag: `"${String(table.revision)}"` }, body: table };
        if (pathname === `/api/tables/v1/tables/${table.id}/rows`)
          return { body: { items: rows, next_cursor: null } };
        if (pathname === `/api/tables/v1/tables/${table.id}/export`)
          return { type: "application/zip", body: archive };
        const found = rows.find((one) => one.id === /\/rows\/([^/]+)$/.exec(pathname)?.[1]);
        return found ? { headers: { etag: `"${String(found.revision)}"` }, body: found } : undefined;
      },
    });
    const browser = await chromium.launch();
    try {
      for (const [size, viewport] of [["compact", COMPACT], ["wide", WIDE]] as const) {
        const { page, errors, grid } = await openTable(browser, backend, viewport);
        for (const column of size === "wide" ? ["Name", "Price", "Bought", "In stock", "Location"] : ["Name"])
          await grid.getByRole("columnheader", { name: column }).first().waitFor();
        await grid.getByRole("cell", { name: "Drill" }).first().waitFor();
        await expectFits(page, viewport.width);
        if (shots && size === "wide")
          await page.screenshot({ path: join(shots, `tables-grid-${time}.png`), animations: "disabled" });
        const more = page.getByRole("button", { name: "More actions", exact: true });
        await more.focus();
        await page.keyboard.press("Enter");
        // The menu takes the focus a moment after it opens. Publish as app is last.
        const focused = (item: string) =>
          expect.poll(() => more.evaluate((el) => (el.getRootNode() as ShadowRoot).activeElement?.textContent?.trim())).toBe(item);
        await focused("Refresh");
        await page.keyboard.press("End");
        await focused("Publish as app");
        await page.keyboard.press("Enter");
        const publishDialog = page.getByRole("dialog", { name: "Publish as app" });
        await publishDialog.waitFor();
        await expect.poll(() => publishDialog.evaluate((el) => el.contains((el.getRootNode() as ShadowRoot).activeElement))).toBe(true);
        await expectFits(page, viewport.width);
        if (shots)
          await page.screenshot({ path: join(shots, `tables-publish-${size}-${time}.png`), animations: "disabled" });
        await page.keyboard.press("Escape");
        await publishDialog.waitFor({ state: "hidden" });
        await expect.poll(() => more.evaluate((el) => el === (el.getRootNode() as ShadowRoot).activeElement)).toBe(true);
        const detail = await openDetail(page, grid);
        await expectFits(page, viewport.width);
        if (shots && size === "compact")
          await page.screenshot({ path: join(shots, `tables-editor-${time}.png`), animations: "disabled" });
        await detail.getByRole("button", { name: "Cancel", exact: true }).click();
        await detail.waitFor({ state: "hidden" });
        await choose(page, "Share");
        const share = page.getByRole("dialog", { name: "Share “Household inventory”" });
        await share.waitFor();
        await share.getByRole("combobox", { name: "Access for Grace" }).waitFor();
        await share.getByRole("combobox", { name: "Person" }).waitFor();
        expect(await share.getByRole("button", { name: "Share", exact: true }).isDisabled()).toBe(true);
        await expectFits(page, viewport.width);
        if (shots)
          await page.screenshot({ path: join(shots, `tables-share-${size}-${time}.png`), animations: "disabled" });
        await share.getByRole("button", { name: "Done", exact: true }).click();
        await share.waitFor({ state: "hidden" });
        const exporting = page.waitForEvent("download");
        await choose(page, "Export");
        const prompt = page.getByRole("dialog", { name: "Export “Household inventory”" });
        await prompt.waitFor();
        await prompt.getByText(/including filtered-out rows/).waitFor();
        await prompt.getByText(/after access is revoked/).waitFor();
        await expectFits(page, viewport.width);
        if (shots)
          await page.screenshot({ path: join(shots, `tables-export-${size}-${time}.png`), animations: "disabled" });
        await prompt.getByRole("button", { name: "Save ZIP", exact: true }).click();
        const download = await exporting;
        expect(download.suggestedFilename()).toBe("Household inventory.zip");
        const stream = await download.createReadStream();
        const chunks: Buffer[] = [];
        for await (const chunk of stream) chunks.push(Buffer.from(chunk));
        expect(Buffer.concat(chunks).equals(archive)).toBe(true);
        await prompt.waitFor({ state: "hidden" });
        expect(
          backend.requests.some((request) => request.method === "GET" && request.path === `/api/tables/v1/tables/${table.id}/export`),
        ).toBe(true);
        expect(errors).toEqual([]);
      }
    } finally {
      await browser.close();
      await backend.close();
    }
  }
});
