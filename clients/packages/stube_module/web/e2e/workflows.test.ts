import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium, type Page } from "playwright";
import { expect, test } from "vitest";
import { SHELL_DIST, startBackend } from "./backend.ts";
import { openFilesHost } from "./files-host.ts";
import { hostScript, renderHostPage } from "./render-host-page.ts";

const shots = process.env["WORKFLOWS_SHOTS"];
const root = new URL("../../../../../", import.meta.url).pathname;
const dist = join(root, "server/crates/stube-workflows/web/dist");
const manifest = join(dist, "stube-bundle.json");
const built =
  existsSync(manifest) && existsSync(join(SHELL_DIST, "importmap.json"));

const uuid = (n: number): string =>
  `0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`;
const fields = { name: uuid(1), stock: uuid(2), minimum: uuid(3) };
const table = {
  id: uuid(20),
  title: "Pantry",
  revision: 1,
  role: "owner",
  fields: [
    { id: fields.name, name: "Name", kind: "text" },
    { id: fields.stock, name: "Stock", kind: "decimal" },
    { id: fields.minimum, name: "Minimum", kind: "decimal" },
  ],
};
const row = {
  id: uuid(30),
  revision: 1,
  cells: {
    [fields.name]: { kind: "text", value: "Milk" },
    [fields.stock]: { kind: "decimal", value: "5" },
    [fields.minimum]: { kind: "decimal", value: "2" },
  },
};
const list = {
  id: uuid(40),
  name: "Shopping",
  revision: 1,
  legacy: null,
  kind: "shared",
  can_change: true,
  seen_by: "household",
  tasks: 0,
};
const offRule = {
  id: `stube:workflows:rule:${uuid(50)}`,
  revision: 1,
  enabled: false,
  available: true,
  label: "Milk",
  collection_id: `stube:tables:collection:${table.id}`,
  row_id: `stube:tables:record:${row.id}`,
  stock_field_id: `stube:tables:field:${fields.stock}`,
  minimum_field_id: `stube:tables:field:${fields.minimum}`,
  list_id: `stube:tasks:list:${list.id}`,
};
const unavailableRule = {
  id: `stube:workflows:rule:${uuid(51)}`,
  revision: 3,
  enabled: true,
  available: false,
};
const COMPACT = { width: 390, height: 844, hasTouch: true };
const WIDE = { width: 1024, height: 768 };

async function expectFits(page: Page, width: number): Promise<void> {
  await expect
    .poll(() => page.evaluate(() => document.documentElement.scrollWidth))
    .toBeLessThanOrEqual(width);
  const spills = await page.evaluate((viewport) => {
    const root = document.querySelector<HTMLElement>("#module")?.shadowRoot;
    if (!root) return ["module not mounted"];
    const bad = [...root.querySelectorAll<HTMLElement>("*")]
      .filter((el) => {
        const overflow = getComputedStyle(el).overflowX;
        return (
          (overflow === "auto" || overflow === "scroll") &&
          el.scrollWidth > el.clientWidth + 1
        );
      })
      .map(
        (el) =>
          `${el.tagName.toLowerCase()} ${String(el.scrollWidth)}>${String(el.clientWidth)}`,
      );
    const host = root.querySelector<HTMLElement>(".module");
    if (host && host.scrollWidth > host.clientWidth + 1)
      bad.push(
        `module ${String(host.scrollWidth)}>${String(host.clientWidth)}`,
      );
    for (const dialog of root.querySelectorAll<HTMLElement>(
      "dialog[open], [role=dialog]",
    )) {
      const box = dialog.getBoundingClientRect();
      if (box.left < -0.5 || box.right > viewport + 0.5)
        bad.push(`dialog ${String(box.left)}..${String(box.right)}`);
    }
    return bad;
  }, width);
  expect(spills).toEqual([]);
}

test.skipIf(!built)(
  "lists and switches a pantry rule at compact and wide widths",
  async () => {
    const bundle = JSON.parse(readFileSync(manifest, "utf8")) as {
      entry: string;
      css: string[];
      contract: string;
      files: string[];
    };
    const at = (name: string) => "/ui/modules/workflows/" + name;
    const importMap = (
      JSON.parse(readFileSync(join(SHELL_DIST, "importmap.json"), "utf8")) as {
        imports: Record<string, string>;
      }
    ).imports;
    const hostPage = (scheme: "light" | "dark") =>
      renderHostPage({
        bridge: hostScript(),
        importMap,
        config: {
          contractVersion: "1.5.0",
          module: { id: "workflows", version: "0.1.0" },
          bundle: {
            entry: at(bundle.entry),
            css: bundle.css.map(at),
            contract: bundle.contract,
          },
          route: "/",
          theme: { scheme, contrast: "normal", reducedMotion: true },
        },
      }).html;
    const browser = await chromium.launch();
    try {
      for (const scheme of shots
        ? (["light", "dark"] as const)
        : (["light"] as const)) {
        const time = scheme === "light" ? "day" : "evening";
        const pageHtml = hostPage(scheme);
        for (const [size, viewport] of [
          ["compact", COMPACT],
          ["wide", WIDE],
        ] as const) {
          const rules: Record<string, unknown>[] = [
            { ...offRule },
            { ...unavailableRule },
          ];
          const backend = await startBackend({
            hostPage: pageHtml,
            api: ({ method, path, body, headers }) => {
              for (const file of bundle.files)
                if (path === at(file))
                  return {
                    body: readFileSync(join(dist, file)),
                    type: file.endsWith(".js") ? "text/javascript" : "text/css",
                  };
              const { pathname } = new URL(path, "http://stube.test");
              if (method === "GET" && pathname === "/api/tables/v1/tables")
                return { body: { items: [table] } };
              if (
                method === "GET" &&
                pathname === `/api/tables/v1/tables/${table.id}/rows`
              )
                return { body: { items: [row], next_cursor: null } };
              if (
                method === "GET" &&
                pathname === `/api/tables/v1/tables/${table.id}/rows/${row.id}`
              )
                return { body: row };
              if (method === "GET" && pathname === "/api/tasks/v1/lists")
                return { body: { items: [list], next_cursor: null } };
              if (method === "GET" && pathname === "/api/workflows/v1/rules")
                return { body: { items: rules, next_cursor: null } };
              const ruleAt = /^\/api\/workflows\/v1\/rules\/([^/]+)$/.exec(
                pathname,
              );
              if (method === "GET" && ruleAt) {
                const found = rules.find((one) =>
                  String(one["id"]).endsWith(ruleAt[1] ?? ""),
                );
                return found ? { body: found } : undefined;
              }
              const conflict = () => ({
                status: 409,
                body: {
                  type: "urn:stube:problem:conflict",
                  title: "Conflict",
                  status: 409,
                },
                type: "application/problem+json",
              });
              if (method === "PUT" && ruleAt) {
                const index = rules.findIndex((one) =>
                  String(one["id"]).endsWith(ruleAt[1] ?? ""),
                );
                const found = rules[index];
                if (
                  !found ||
                  headers["if-match"] !== `"${String(found["revision"])}"`
                )
                  return conflict();
                const input = JSON.parse(body) as Record<string, unknown>;
                const next = {
                  ...found,
                  ...input,
                  enabled: false,
                  revision: Number(found["revision"]) + 1,
                };
                rules.splice(index, 1, next);
                return { body: next };
              }
              if (method === "DELETE" && ruleAt) {
                const index = rules.findIndex((one) =>
                  String(one["id"]).endsWith(ruleAt[1] ?? ""),
                );
                const found = rules[index];
                if (
                  !found ||
                  headers["if-match"] !== `"${String(found["revision"])}"`
                )
                  return conflict();
                rules.splice(index, 1);
                return { status: 204, body: "" };
              }
              const changeAt =
                /^\/api\/workflows\/v1\/rules\/([^/]+)\/(enable|disable)$/.exec(
                  pathname,
                );
              if (method === "POST" && changeAt) {
                const index = rules.findIndex((one) =>
                  String(one["id"]).endsWith(changeAt[1] ?? ""),
                );
                const found = rules[index];
                if (
                  !found ||
                  headers["if-match"] !== `"${String(found["revision"])}"`
                )
                  return {
                    status: 409,
                    body: {
                      type: "urn:stube:problem:conflict",
                      title: "Conflict",
                      status: 409,
                    },
                    type: "application/problem+json",
                  };
                if (changeAt[2] === "enable") JSON.parse(body);
                const next = {
                  ...found,
                  enabled: changeAt[2] === "enable",
                  revision: Number(found["revision"]) + 1,
                };
                rules.splice(index, 1, next);
                return { body: next };
              }
              return undefined;
            },
          });
          try {
            const { page, errors } = await openFilesHost(
              browser,
              backend,
              viewport,
            );
            await page.getByRole("heading", { name: "Workflows" }).waitFor();
            const item = page.getByRole("listitem").filter({ hasText: "Milk" });
            await item.getByText("Off", { exact: true }).waitFor();
            await item.getByText("Pantry → Shopping").waitFor();
            await page
              .getByText(
                "You can no longer see the table or list of this rule.",
              )
              .waitFor();
            await expectFits(page, viewport.width);
            if (shots && size === "compact")
              await page.screenshot({
                path: join(shots, `workflows-unavailable-${time}.png`),
                animations: "disabled",
              });

            await item.getByRole("button", { name: "Turn on" }).click();
            const dialog = page.getByRole("dialog", { name: "Turn on rule" });
            await dialog
              .getByText(
                "When Stock of Milk falls below Minimum (now 5, minimum 2)",
              )
              .waitFor();
            await expectFits(page, viewport.width);
            if (shots && size === "compact")
              await page.screenshot({
                path: join(shots, `workflows-turn-on-${time}.png`),
                animations: "disabled",
              });
            await dialog.getByRole("button", { name: "Turn on rule" }).click();
            await dialog.waitFor({ state: "hidden" });
            await item.getByText("On", { exact: true }).waitFor();
            if (shots)
              await page.screenshot({
                path: join(shots, `workflows-list-${size}-${time}.png`),
                animations: "disabled",
              });
            const enables = backend.requests.filter(
              (request) =>
                request.method === "POST" &&
                request.path ===
                  `/api/workflows/v1/rules/${offRule.id.slice(-36)}/enable`,
            );
            expect(enables).toHaveLength(1);
            expect(enables[0]?.headers["if-match"]).toBe('"1"');
            expect(enables[0]?.headers["idempotency-key"]).toBeTruthy();
            expect(JSON.parse(enables[0]?.body ?? "{}")).toMatchObject({
              collection_id: offRule.collection_id,
              row_id: offRule.row_id,
              stock_field_id: offRule.stock_field_id,
              minimum_field_id: offRule.minimum_field_id,
              list_id: offRule.list_id,
              label: "Milk",
            });

            await item.getByRole("button", { name: "Turn off" }).click();
            await item.getByText("Off", { exact: true }).waitFor();
            await page
              .getByText(
                "Rule turned off. Additions that were still waiting are cancelled.",
              )
              .waitFor();
            await expectFits(page, viewport.width);

            await item
              .getByRole("button", { name: "More actions for Milk" })
              .click();
            const menu = page.getByRole("menu");
            await menu.waitFor();
            await expectFits(page, viewport.width);
            if (shots)
              await page.screenshot({
                path: join(shots, `workflows-menu-${size}-${time}.png`),
                animations: "disabled",
              });
            await page.getByRole("menuitem", { name: "Change" }).click();
            await page.getByRole("heading", { name: "Change rule" }).waitFor();
            await page
              .getByText(
                "When Stock of Milk falls below Minimum (now 5, minimum 2)",
              )
              .waitFor();
            await expectFits(page, viewport.width);
            if (shots)
              await page.screenshot({
                path: join(shots, `workflows-change-${size}-${time}.png`),
                animations: "disabled",
              });
            await page.getByLabel("Item").fill("Oat milk");
            await page
              .getByRole("button", { name: "Save and turn on" })
              .click();
            await page.getByRole("heading", { name: "Workflows" }).waitFor();
            await page.getByText("Rule turned on.").waitFor();
            const changed = page
              .getByRole("listitem")
              .filter({ hasText: "Oat milk" });
            await changed.getByText("On", { exact: true }).waitFor();
            const puts = backend.requests.filter(
              (request) =>
                request.method === "PUT" &&
                request.path ===
                  `/api/workflows/v1/rules/${offRule.id.slice(-36)}`,
            );
            expect(puts).toHaveLength(1);
            expect(puts[0]?.headers["if-match"]).toBe('"3"');
            expect(puts[0]?.headers["idempotency-key"]).toBeTruthy();
            expect(JSON.parse(puts[0]?.body ?? "{}")).toMatchObject({
              label: "Oat milk",
            });
            const allEnables = backend.requests.filter(
              (request) =>
                request.method === "POST" &&
                request.path ===
                  `/api/workflows/v1/rules/${offRule.id.slice(-36)}/enable`,
            );
            expect(allEnables).toHaveLength(2);
            expect(allEnables[1]?.headers["if-match"]).toBe('"4"');
            expect(allEnables[1]?.headers["idempotency-key"]).toBeTruthy();
            expect(allEnables[1]?.headers["idempotency-key"]).not.toBe(
              allEnables[0]?.headers["idempotency-key"],
            );

            await changed
              .getByRole("button", { name: "More actions for Oat milk" })
              .click();
            await page.getByRole("menuitem", { name: "Delete" }).click();
            const remove = page.getByRole("dialog", { name: "Delete rule?" });
            await remove.getByText("Oat milk").waitFor();
            await remove
              .getByText(
                "Additions that are still waiting are cancelled. Items already on the list stay. This cannot be undone.",
              )
              .waitFor();
            await remove.getByText("Its history is deleted too.").waitFor();
            await expectFits(page, viewport.width);
            if (shots)
              await page.screenshot({
                path: join(shots, `workflows-delete-${size}-${time}.png`),
                animations: "disabled",
              });
            await remove.getByRole("button", { name: "Delete rule" }).click();
            await remove.waitFor({ state: "hidden" });
            await page.getByText("Rule deleted.").waitFor();
            expect(rules).toHaveLength(1);
            const deletes = backend.requests.filter(
              (request) =>
                request.method === "DELETE" &&
                request.path ===
                  `/api/workflows/v1/rules/${offRule.id.slice(-36)}`,
            );
            expect(deletes).toHaveLength(1);
            expect(deletes[0]?.headers["if-match"]).toBe('"5"');
            expect(deletes[0]?.headers["idempotency-key"]).toBeTruthy();
            await expect
              .poll(() =>
                page
                  .getByRole("button", {
                    name: "More actions for Rule without a name",
                  })
                  .evaluate(
                    (el) =>
                      el ===
                      (el.getRootNode() as Document | ShadowRoot).activeElement,
                  ),
              )
              .toBe(true);
            await expectFits(page, viewport.width);
            expect(errors).toEqual([]);
            await page.close();
          } finally {
            await backend.close();
          }
        }
      }
    } finally {
      await browser.close();
    }
  },
);

test.skipIf(!built)(
  "creates a pantry rule at compact and wide widths",
  async () => {
    const bundle = JSON.parse(readFileSync(manifest, "utf8")) as {
      entry: string;
      css: string[];
      contract: string;
      files: string[];
    };
    const at = (name: string) => "/ui/modules/workflows/" + name;
    const importMap = (
      JSON.parse(readFileSync(join(SHELL_DIST, "importmap.json"), "utf8")) as {
        imports: Record<string, string>;
      }
    ).imports;
    const hostPage = (scheme: "light" | "dark") =>
      renderHostPage({
        bridge: hostScript(),
        importMap,
        config: {
          contractVersion: "1.5.0",
          module: { id: "workflows", version: "0.1.0" },
          bundle: {
            entry: at(bundle.entry),
            css: bundle.css.map(at),
            contract: bundle.contract,
          },
          route: "/",
          theme: { scheme, contrast: "normal", reducedMotion: true },
        },
      }).html;
    const browser = await chromium.launch();
    try {
      for (const scheme of shots
        ? (["light", "dark"] as const)
        : (["light"] as const)) {
        const time = scheme === "light" ? "day" : "evening";
        const pageHtml = hostPage(scheme);
        for (const [size, viewport] of [
          ["compact", COMPACT],
          ["wide", WIDE],
        ] as const) {
          const rules: Record<string, unknown>[] = [];
          const backend = await startBackend({
            hostPage: pageHtml,
            api: ({ method, path, body, headers }) => {
              for (const file of bundle.files)
                if (path === at(file))
                  return {
                    body: readFileSync(join(dist, file)),
                    type: file.endsWith(".js") ? "text/javascript" : "text/css",
                  };
              const { pathname } = new URL(path, "http://stube.test");
              if (method === "GET" && pathname === "/api/tables/v1/tables")
                return { body: { items: [table] } };
              if (
                method === "GET" &&
                pathname === `/api/tables/v1/tables/${table.id}/rows`
              )
                return { body: { items: [row], next_cursor: null } };
              if (
                method === "GET" &&
                pathname === `/api/tables/v1/tables/${table.id}/rows/${row.id}`
              )
                return { body: row };
              if (method === "GET" && pathname === "/api/tasks/v1/lists")
                return { body: { items: [list], next_cursor: null } };
              if (method === "GET" && pathname === "/api/workflows/v1/rules")
                return { body: { items: rules, next_cursor: null } };
              const ruleAt = /^\/api\/workflows\/v1\/rules\/([^/]+)$/.exec(
                pathname,
              );
              if (method === "GET" && ruleAt) {
                const found = rules.find((one) =>
                  String(one["id"]).endsWith(ruleAt[1] ?? ""),
                );
                return found ? { body: found } : undefined;
              }
              if (method === "POST" && pathname === "/api/workflows/v1/rules") {
                const input = JSON.parse(body) as Record<string, unknown>;
                const made = {
                  id: `stube:workflows:rule:${uuid(50)}`,
                  revision: 1,
                  enabled: false,
                  available: true,
                  ...input,
                };
                rules.push(made);
                return {
                  status: 201,
                  headers: { etag: '"1"' },
                  body: made,
                };
              }
              const enableAt =
                /^\/api\/workflows\/v1\/rules\/([^/]+)\/enable$/.exec(pathname);
              if (method === "POST" && enableAt) {
                const found = rules.find((one) =>
                  String(one["id"]).endsWith(enableAt[1] ?? ""),
                );
                if (!found || headers["if-match"] !== '"1"')
                  return {
                    status: 409,
                    body: {
                      type: "urn:stube:problem:conflict",
                      title: "Conflict",
                      status: 409,
                    },
                    type: "application/problem+json",
                  };
                const next = { ...found, enabled: true, revision: 2 };
                rules.splice(rules.indexOf(found), 1, next);
                return { body: next };
              }
              return undefined;
            },
          });
          try {
            const { page, errors } = await openFilesHost(
              browser,
              backend,
              viewport,
            );
            await page.getByRole("heading", { name: "Workflows" }).waitFor();
            await page.getByRole("button", { name: "New rule" }).click();
            await page
              .getByRole("heading", { name: "Set up a rule" })
              .waitFor();
            await page.getByRole("radio", { name: "Pantry" }).check();
            await page.getByRole("combobox", { name: "Row" }).click();
            await page
              .getByRole("option", { name: "Milk", exact: true })
              .click();
            await page.getByRole("combobox", { name: "Stock field" }).click();
            await page
              .getByRole("option", { name: "Stock", exact: true })
              .click();
            await page.getByRole("combobox", { name: "Minimum field" }).click();
            await page
              .getByRole("option", { name: "Minimum", exact: true })
              .click();
            await page.getByRole("radio", { name: "Shopping" }).check();
            expect(await page.getByLabel("Item").inputValue()).toBe("Milk");
            await page
              .getByText(
                "When Stock of Milk falls below Minimum (now 5, minimum 2)",
              )
              .waitFor();
            await page.getByText("Milk is added to Shopping.").waitFor();
            await page
              .getByText(
                "Nothing is added now. It happens each time the stock falls from the minimum or more to below it.",
              )
              .waitFor();
            await expectFits(page, viewport.width);
            if (shots)
              await page.screenshot({
                path: join(shots, `workflows-editor-${size}-${time}.png`),
                animations: "disabled",
              });

            await page.getByRole("button", { name: "Turn on rule" }).click();
            await page.getByRole("heading", { name: "Workflows" }).waitFor();
            const item = page.getByRole("listitem").filter({ hasText: "Milk" });
            await item.getByText("On", { exact: true }).waitFor();
            await expectFits(page, viewport.width);
            if (shots)
              await page.screenshot({
                path: join(shots, `workflows-created-${size}-${time}.png`),
                animations: "disabled",
              });
            expect(rules).toHaveLength(1);
            expect(rules[0]).toMatchObject({
              enabled: true,
              label: "Milk",
              collection_id: `stube:tables:collection:${table.id}`,
              row_id: `stube:tables:record:${row.id}`,
              stock_field_id: `stube:tables:field:${fields.stock}`,
              minimum_field_id: `stube:tables:field:${fields.minimum}`,
              list_id: `stube:tasks:list:${list.id}`,
            });
            const creates = backend.requests.filter(
              (request) =>
                request.method === "POST" &&
                request.path === "/api/workflows/v1/rules",
            );
            const enables = backend.requests.filter(
              (request) =>
                request.method === "POST" &&
                request.path === `/api/workflows/v1/rules/${uuid(50)}/enable`,
            );
            expect(creates).toHaveLength(1);
            expect(enables).toHaveLength(1);
            expect(enables[0]?.headers["if-match"]).toBe('"1"');
            expect(creates[0]?.headers["idempotency-key"]).toBeTruthy();
            expect(enables[0]?.headers["idempotency-key"]).toBeTruthy();
            expect(enables[0]?.headers["idempotency-key"]).not.toBe(
              creates[0]?.headers["idempotency-key"],
            );
            expect(errors).toEqual([]);
            await page.close();
          } finally {
            await backend.close();
          }
        }
      }
    } finally {
      await browser.close();
    }
  },
);

test.skipIf(!built)(
  "shows and retries run history at compact and wide widths",
  async () => {
    const bundle = JSON.parse(readFileSync(manifest, "utf8")) as {
      entry: string;
      css: string[];
      contract: string;
      files: string[];
    };
    const at = (name: string) => "/ui/modules/workflows/" + name;
    const importMap = (
      JSON.parse(readFileSync(join(SHELL_DIST, "importmap.json"), "utf8")) as {
        imports: Record<string, string>;
      }
    ).imports;
    const hostPage = (scheme: "light" | "dark") =>
      renderHostPage({
        bridge: hostScript(),
        importMap,
        config: {
          contractVersion: "1.5.0",
          module: { id: "workflows", version: "0.1.0" },
          bundle: {
            entry: at(bundle.entry),
            css: bundle.css.map(at),
            contract: bundle.contract,
          },
          route: "/",
          theme: { scheme, contrast: "normal", reducedMotion: true },
        },
      }).html;
    const emptyRule = {
      ...offRule,
      id: `stube:workflows:rule:${uuid(52)}`,
      label: "Bread",
    };
    const failedRun = {
      id: `stube:workflows:run:${uuid(60)}`,
      rule_id: offRule.id,
      available: true,
      status: "failed",
      reason: "temporary_failure",
      uncertain: true,
      can_retry: true,
      created_at: "2027-01-01T10:00:00Z",
      updated_at: "2027-01-01T10:00:05Z",
    };
    const succeededRun = {
      id: `stube:workflows:run:${uuid(61)}`,
      rule_id: offRule.id,
      available: true,
      status: "succeeded",
      reason: null,
      uncertain: false,
      can_retry: false,
      created_at: "2027-01-01T09:00:00Z",
      updated_at: "2027-01-01T09:00:05Z",
    };
    const cancelledRun = {
      id: `stube:workflows:run:${uuid(62)}`,
      rule_id: offRule.id,
      available: true,
      status: "cancelled",
      reason: "rule_changed",
      uncertain: false,
      can_retry: false,
      created_at: "2027-01-01T08:00:00Z",
      updated_at: "2027-01-01T08:00:05Z",
    };
    const hiddenRun = {
      id: `stube:workflows:run:${uuid(63)}`,
      rule_id: offRule.id,
      available: false,
      status: "stopped",
    };
    const browser = await chromium.launch();
    try {
      for (const scheme of shots
        ? (["light", "dark"] as const)
        : (["light"] as const)) {
        const time = scheme === "light" ? "day" : "evening";
        const pageHtml = hostPage(scheme);
        for (const [size, viewport] of [
          ["compact", COMPACT],
          ["wide", WIDE],
        ] as const) {
          const rules: Record<string, unknown>[] = [
            { ...offRule, enabled: true },
            { ...emptyRule },
          ];
          const runs: Record<string, unknown>[] = [
            failedRun,
            succeededRun,
            cancelledRun,
            hiddenRun,
          ];
          const backend = await startBackend({
            hostPage: pageHtml,
            api: ({ method, path, headers }) => {
              for (const file of bundle.files)
                if (path === at(file))
                  return {
                    body: readFileSync(join(dist, file)),
                    type: file.endsWith(".js") ? "text/javascript" : "text/css",
                  };
              const { pathname } = new URL(path, "http://stube.test");
              if (method === "GET" && pathname === "/api/tables/v1/tables")
                return { body: { items: [table] } };
              if (method === "GET" && pathname === "/api/tasks/v1/lists")
                return { body: { items: [list], next_cursor: null } };
              if (method === "GET" && pathname === "/api/workflows/v1/rules")
                return { body: { items: rules, next_cursor: null } };
              const ruleRuns =
                /^\/api\/workflows\/v1\/rules\/([^/]+)\/runs$/.exec(
                  pathname,
                );
              if (method === "GET" && ruleRuns) {
                const own =
                  ruleRuns[1] === offRule.id.slice(-36) ? runs : [];
                return { body: { items: own, next_cursor: null } };
              }
              const retryAt =
                /^\/api\/workflows\/v1\/runs\/([^/]+)\/retry$/.exec(pathname);
              if (method === "POST" && retryAt) {
                if (headers["idempotency-key"] === undefined)
                  return {
                    status: 400,
                    body: {
                      type: "urn:stube:problem:validation",
                      title: "Missing key",
                      status: 400,
                    },
                    type: "application/problem+json",
                  };
                const index = runs.findIndex(
                  (one) => String(one["id"]).endsWith(retryAt[1] ?? ""),
                );
                const found = runs[index];
                if (!found || found["can_retry"] !== true)
                  return {
                    status: 409,
                    body: {
                      type: "urn:stube:problem:conflict",
                      title: "Conflict",
                      status: 409,
                    },
                    type: "application/problem+json",
                  };
                const next = {
                  ...found,
                  status: "pending",
                  reason: null,
                  can_retry: false,
                };
                runs.splice(index, 1, next);
                return { body: next };
              }
              const runAt = /^\/api\/workflows\/v1\/runs\/([^/]+)$/.exec(
                pathname,
              );
              if (method === "GET" && runAt) {
                const found = runs.find((one) =>
                  String(one["id"]).endsWith(runAt[1] ?? ""),
                );
                return found ? { body: found } : undefined;
              }
              const ruleAt = /^\/api\/workflows\/v1\/rules\/([^/]+)$/.exec(
                pathname,
              );
              if (method === "GET" && ruleAt) {
                const found = rules.find((one) =>
                  String(one["id"]).endsWith(ruleAt[1] ?? ""),
                );
                return found ? { body: found } : undefined;
              }
              return undefined;
            },
          });
          try {
            const { page, errors } = await openFilesHost(
              browser,
              backend,
              viewport,
            );
            await page.getByRole("heading", { name: "Workflows" }).waitFor();
            const milk = page
              .getByRole("listitem")
              .filter({ hasText: "Milk" });
            await milk
              .getByRole("button", { name: "More actions for Milk" })
              .click();
            await page.getByRole("menuitem", { name: "History" }).click();
            await page.getByRole("heading", { name: "History" }).waitFor();
            await page.getByText("Pantry → Shopping").waitFor();
            await page
              .getByText("Did not work because of a temporary problem.")
              .waitFor();
            await page
              .getByText("The item may already be on the list.")
              .waitFor();
            await page.getByText("Added to the list.").waitFor();
            await page
              .getByText(
                "Stopped because access ended or the rule was turned off.",
              )
              .waitFor();
            await page
              .getByText(
                "An item that is already on the list is not added twice.",
              )
              .waitFor();
            await expectFits(page, viewport.width);
            if (shots)
              await page.screenshot({
                path: join(shots, `workflows-history-${size}-${time}.png`),
                animations: "disabled",
              });
            await page.getByRole("button", { name: "Try again" }).click();
            await page.getByText("Trying again.").waitFor();
            await page.getByText("Waiting.").waitFor();
            await expectFits(page, viewport.width);
            if (shots)
              await page.screenshot({
                path: join(
                  shots,
                  `workflows-history-retrying-${size}-${time}.png`,
                ),
                animations: "disabled",
              });
            const retries = backend.requests.filter(
              (request) =>
                request.method === "POST" &&
                request.path ===
                  `/api/workflows/v1/runs/${uuid(60)}/retry`,
            );
            expect(retries).toHaveLength(1);
            expect(retries[0]?.headers["idempotency-key"]).toBeTruthy();
            expect(retries[0]?.body).toBe("");
            runs[0] = {
              ...runs[0],
              status: "succeeded",
              reason: null,
              uncertain: false,
              can_retry: false,
            };
            await page.evaluate(() =>
              document.dispatchEvent(new Event("visibilitychange")),
            );
            await page.getByText("Added to the list.").first().waitFor();
            await expectFits(page, viewport.width);

            await page.getByRole("button", { name: "Back" }).click();
            await page.getByRole("heading", { name: "Workflows" }).waitFor();
            const bread = page
              .getByRole("listitem")
              .filter({ hasText: "Bread" });
            await bread
              .getByRole("button", { name: "More actions for Bread" })
              .click();
            await page.getByRole("menuitem", { name: "History" }).click();
            await page.getByRole("heading", { name: "History" }).waitFor();
            await page.getByRole("heading", { name: "Nothing yet." }).waitFor();
            await page
              .getByText("Each time this rule adds an item, it shows here.")
              .waitFor();
            await expectFits(page, viewport.width);
            if (shots)
              await page.screenshot({
                path: join(
                  shots,
                  `workflows-history-empty-${size}-${time}.png`,
                ),
                animations: "disabled",
              });
            expect(errors).toEqual([]);
            await page.close();
          } finally {
            await backend.close();
          }
        }
      }
    } finally {
      await browser.close();
    }
  },
);

type WorkflowsBundle = {
  entry: string;
  css: string[];
  contract: string;
  files: string[];
};

function workflowsBundle(): WorkflowsBundle {
  return JSON.parse(readFileSync(manifest, "utf8")) as WorkflowsBundle;
}

function workflowsHost(
  bundle: WorkflowsBundle,
  options: {
    scheme?: "light" | "dark";
    route?: string;
    textScale?: number;
  } = {},
): string {
  const at = (name: string) => "/ui/modules/workflows/" + name;
  const importMap = (
    JSON.parse(readFileSync(join(SHELL_DIST, "importmap.json"), "utf8")) as {
      imports: Record<string, string>;
    }
  ).imports;
  return renderHostPage({
    bridge: hostScript(),
    importMap,
    config: {
      contractVersion: "1.5.0",
      module: { id: "workflows", version: "0.1.0" },
      bundle: {
        entry: at(bundle.entry),
        css: bundle.css.map(at),
        contract: bundle.contract,
      },
      route: options.route ?? "/",
      theme: {
        scheme: options.scheme ?? "light",
        contrast: "normal",
        reducedMotion: true,
        ...(options.textScale === undefined
          ? {}
          : { textScale: options.textScale }),
      },
    },
  }).html;
}

async function touchTarget(page: Page): Promise<number> {
  return page.evaluate(() => {
    const value = getComputedStyle(document.documentElement)
      .getPropertyValue("--touch-target")
      .trim();
    return Number.parseFloat(value);
  });
}

async function shortControls(page: Page, minimum: number): Promise<string[]> {
  return page.evaluate(async (min: number) => {
    const root = document.querySelector<HTMLElement>("#module")?.shadowRoot;
    if (!root) return ["module not mounted"];
    const selector = [
      "button",
      "[role=button]",
      "[role=combobox]",
      "[role=menuitem]",
      "[role=option]",
      "input:not([type=hidden])",
      "textarea",
      "select",
      "a[href]",
    ].join(",");
    const elements = [...root.querySelectorAll<HTMLElement>(selector)].filter(
      (element) => {
        const style = getComputedStyle(element);
        return style.visibility !== "hidden" && style.display !== "none";
      },
    );
    const animations = new Set<Animation>();
    for (const element of elements) {
      for (let node: Element | null = element; node !== null; ) {
        const found = node.getAnimations({ subtree: node === element });
        for (const animation of found)
          if (animation.effect?.getComputedTiming().iterations !== Infinity)
            animations.add(animation);
        const rootNode = node.getRootNode();
        node =
          node.parentElement ??
          (rootNode instanceof ShadowRoot ? rootNode.host : null);
      }
    }
    await Promise.all(
      [...animations].map((animation) =>
        animation.finished.catch(() => undefined),
      ),
    );
    const bad: string[] = [];
    for (const element of elements) {
      const target = element.matches('input[type="radio"]')
        ? (element.parentElement ?? element)
        : element;
      const rect = target.getBoundingClientRect();
      if (rect.width === 0 || rect.height === 0) continue;
      if (rect.height < min) {
        const name = (
          element.getAttribute("aria-label") ??
          element.textContent ??
          ""
        )
          .trim()
          .slice(0, 30);
        bad.push(
          `${element.tagName.toLowerCase()} ${JSON.stringify(name)} ${rect.height.toFixed(1)} < ${String(min)}`,
        );
      }
    }
    return bad;
  }, minimum);
}

async function visitWorkflowScreens(
  page: Page,
  options: { minimum: number; fits: boolean; shots?: string | undefined },
): Promise<void> {
  const tall = async (where: string): Promise<void> => {
    expect(await shortControls(page, options.minimum), where).toEqual([]);
    if (options.fits) await expectFits(page, 390);
  };
  const shot = async (name: string): Promise<void> => {
    if (options.shots)
      await page.screenshot({
        path: join(options.shots, name),
        animations: "disabled",
      });
  };

  await page.getByRole("heading", { name: "Workflows" }).waitFor();
  const milk = page.getByRole("listitem").filter({ hasText: "Milk" });
  const bread = page.getByRole("listitem").filter({ hasText: "Bread" });
  await milk.getByText("Off", { exact: true }).waitFor();
  await bread.getByText("On", { exact: true }).waitFor();
  await tall("list");
  await shot("workflows-390-list.png");

  await milk.getByRole("button", { name: "Turn on" }).click();
  const turnOn = page.getByRole("dialog", { name: "Turn on rule" });
  await turnOn
    .getByText("When Stock of Milk falls below Minimum (now 5, minimum 2)")
    .waitFor();
  await tall("turn on dialog");
  await turnOn.getByRole("button", { name: "Cancel" }).click();
  await turnOn.waitFor({ state: "hidden" });

  await bread.getByRole("button", { name: "More actions for Bread" }).click();
  const menu = page.getByRole("menu");
  await menu.waitFor();
  await tall("rule menu");
  await page.getByRole("menuitem", { name: "Change" }).click();
  const change = page.getByRole("dialog", { name: "Change rule" });
  await change
    .getByText(
      "To change this rule, it is turned off first. Additions that are still waiting are cancelled.",
    )
    .waitFor();
  await tall("change dialog");
  await change.getByRole("button", { name: "Cancel" }).click();
  await change.waitFor({ state: "hidden" });

  await bread.getByRole("button", { name: "More actions for Bread" }).click();
  await page.getByRole("menuitem", { name: "Delete" }).click();
  const remove = page.getByRole("dialog", { name: "Delete rule?" });
  await remove.getByText("Bread").first().waitFor();
  await tall("delete dialog");
  await remove.getByRole("button", { name: "Cancel" }).click();
  await remove.waitFor({ state: "hidden" });

  await page.getByRole("button", { name: "New rule" }).click();
  await page.getByRole("heading", { name: "Set up a rule" }).waitFor();
  await tall("editor start");
  await page.getByRole("radio", { name: "Pantry" }).check();
  await page.getByRole("combobox", { name: "Row" }).click();
  await tall("row options");
  await page.getByRole("option", { name: "Milk", exact: true }).click();
  await page.getByRole("combobox", { name: "Stock field" }).click();
  await page.getByRole("option", { name: "Stock", exact: true }).click();
  await page.getByRole("combobox", { name: "Minimum field" }).click();
  await page.getByRole("option", { name: "Minimum", exact: true }).click();
  await page.getByRole("radio", { name: "Shopping" }).check();
  await page
    .getByText("When Stock of Milk falls below Minimum (now 5, minimum 2)")
    .waitFor();
  await tall("editor filled");
  await shot("workflows-390-editor.png");
  await page.getByRole("button", { name: "Cancel" }).click();
  await page.getByRole("heading", { name: "Workflows" }).waitFor();
  await bread.getByText("On", { exact: true }).waitFor();

  await bread.getByRole("button", { name: "More actions for Bread" }).click();
  await page.getByRole("menuitem", { name: "History" }).click();
  await page.getByRole("heading", { name: "History" }).waitFor();
  await page
    .getByText("Did not work because of a temporary problem.")
    .waitFor();
  await page.getByRole("button", { name: "Try again" }).waitFor();
  await tall("history");
  await shot("workflows-390-history.png");
}

const onRule = {
  ...offRule,
  id: `stube:workflows:rule:${uuid(52)}`,
  revision: 2,
  enabled: true,
  label: "Bread",
};

const breadRun = {
  id: `stube:workflows:run:${uuid(60)}`,
  rule_id: onRule.id,
  available: true,
  status: "failed",
  reason: "temporary_failure",
  uncertain: true,
  can_retry: true,
  created_at: "2027-01-01T10:00:00Z",
  updated_at: "2027-01-01T10:00:05Z",
};

function pantryApi(
  rules: Record<string, unknown>[],
  runs: Record<string, unknown>[],
) {
  return ({
    method,
    path,
  }: {
    method: string;
    path: string;
  }): { body: unknown } | undefined => {
    const { pathname } = new URL(path, "http://stube.test");
    if (method === "GET" && pathname === "/api/tables/v1/tables")
      return { body: { items: [table] } };
    if (
      method === "GET" &&
      pathname === `/api/tables/v1/tables/${table.id}/rows`
    )
      return { body: { items: [row], next_cursor: null } };
    if (
      method === "GET" &&
      pathname === `/api/tables/v1/tables/${table.id}/rows/${row.id}`
    )
      return { body: row };
    if (method === "GET" && pathname === "/api/tasks/v1/lists")
      return { body: { items: [list], next_cursor: null } };
    if (method === "GET" && pathname === "/api/workflows/v1/rules")
      return { body: { items: rules, next_cursor: null } };
    const ruleAt = /^\/api\/workflows\/v1\/rules\/([^/]+)$/.exec(pathname);
    if (method === "GET" && ruleAt) {
      const found = rules.find((one) =>
        String(one["id"]).endsWith(ruleAt[1] ?? ""),
      );
      return found ? { body: found } : undefined;
    }
    const runsAt = /^\/api\/workflows\/v1\/rules\/([^/]+)\/runs$/.exec(
      pathname,
    );
    if (method === "GET" && runsAt) {
      const found = rules.find((one) =>
        String(one["id"]).endsWith(runsAt[1] ?? ""),
      );
      const own = found
        ? runs.filter((one) =>
            String(one["rule_id"]).endsWith(runsAt[1] ?? ""),
          )
        : [];
      return { body: { items: own, next_cursor: null } };
    }
    return undefined;
  };
}

test.skipIf(!built)(
  "hub_retry_reflects_web_run_and_revocation",
  async () => {
    const bundle = workflowsBundle();
    const rule = { ...offRule, enabled: true, revision: 2 };
    const elsewhere = {
      id: `stube:workflows:run:${uuid(60)}`,
      rule_id: offRule.id,
      available: true,
      status: "failed",
      reason: "temporary_failure",
      uncertain: true,
      can_retry: true,
      created_at: "2027-01-01T10:00:00Z",
      updated_at: "2027-01-01T10:00:05Z",
    };
    const toRetry = {
      id: `stube:workflows:run:${uuid(61)}`,
      rule_id: offRule.id,
      available: true,
      status: "failed",
      reason: "temporary_failure",
      uncertain: true,
      can_retry: true,
      created_at: "2027-01-01T09:00:00Z",
      updated_at: "2027-01-01T09:00:05Z",
    };
    let runs: Record<string, unknown>[] = [elsewhere, toRetry];
    let revoked = false;
    let dropNextRetry = 1;
    const hostPage = workflowsHost(bundle, {
      route: `/rule/${uuid(50)}/history`,
    });
    const backend = await startBackend({
      hostPage,
      api: ({ method, path, headers }) => {
        for (const file of bundle.files)
          if (path === "/ui/modules/workflows/" + file)
            return {
              body: readFileSync(join(dist, file)),
              type: file.endsWith(".js") ? "text/javascript" : "text/css",
            };
        const { pathname } = new URL(path, "http://stube.test");
        if (method === "GET" && pathname === "/api/tables/v1/tables")
          return { body: { items: [table] } };
        if (method === "GET" && pathname === "/api/tasks/v1/lists")
          return { body: { items: [list], next_cursor: null } };
        if (
          method === "GET" &&
          pathname === `/api/workflows/v1/rules/${uuid(50)}`
        )
          return {
            body: revoked
              ? { id: offRule.id, revision: 3, enabled: true, available: false }
              : rule,
          };
        if (
          method === "GET" &&
          pathname === `/api/workflows/v1/rules/${uuid(50)}/runs`
        )
          return {
            body: {
              items: revoked
                ? runs.map((one) => ({
                    id: one["id"],
                    rule_id: offRule.id,
                    available: false,
                    status: "stopped",
                  }))
                : runs,
              next_cursor: null,
            },
          };
        const retryAt =
          /^\/api\/workflows\/v1\/runs\/([^/]+)\/retry$/.exec(pathname);
        if (method === "POST" && retryAt) {
          if (!headers["idempotency-key"])
            return {
              status: 400,
              type: "application/problem+json",
              body: {
                type: "urn:stube:problem:validation",
                title: "Missing key",
                status: 400,
              },
            };
          if (dropNextRetry > 0) {
            dropNextRetry--;
            return {
              status: 503,
              type: "application/problem+json",
              body: {
                type: "urn:stube:problem:unavailable",
                title: "Unavailable",
                status: 503,
              },
            };
          }
          const index = runs.findIndex((one) =>
            String(one["id"]).endsWith(retryAt[1] ?? ""),
          );
          const found = runs[index];
          if (!found || found["can_retry"] !== true)
            return {
              status: 409,
              type: "application/problem+json",
              body: {
                type: "urn:stube:problem:conflict",
                title: "Conflict",
                status: 409,
              },
            };
          const next = {
            ...found,
            status: "pending",
            reason: null,
            uncertain: false,
            can_retry: false,
          };
          runs.splice(index, 1, next);
          return { body: next };
        }
        return undefined;
      },
    });
    const browser = await chromium.launch();
    try {
      const { page, errors } = await openFilesHost(
        browser,
        backend,
        COMPACT,
      );
      await page.getByRole("heading", { name: "History" }).waitFor();
      const elsewhereLine = page.locator(`[data-run="${uuid(60)}"]`);
      const retryLine = page.locator(`[data-run="${uuid(61)}"]`);
      await page.getByText("Milk").waitFor();
      await page.getByText("Pantry → Shopping").waitFor();
      await elsewhereLine
        .getByText("Did not work because of a temporary problem.")
        .waitFor();
      await retryLine.getByRole("button", { name: "Try again" }).waitFor();

      runs = runs.map((one) =>
        one["id"] === elsewhere.id
          ? {
              ...one,
              status: "succeeded",
              reason: null,
              uncertain: false,
              can_retry: false,
            }
          : one,
      );
      await page.evaluate(() =>
        document.dispatchEvent(new Event("visibilitychange")),
      );
      await elsewhereLine.getByText("Added to the list.").waitFor();
      expect(
        await elsewhereLine.getByRole("button", { name: "Try again" }).count(),
      ).toBe(0);

      await retryLine.getByRole("button", { name: "Try again" }).click();
      await page
        .getByText("Could not confirm. Try again: an item is not added twice.")
        .waitFor();
      await retryLine.getByRole("button", { name: "Try again" }).click();
      await retryLine.getByText("Waiting.").waitFor();
      const retries = backend.requests.filter(
        (request) =>
          request.method === "POST" &&
          request.path === `/api/workflows/v1/runs/${uuid(61)}/retry`,
      );
      expect(retries).toHaveLength(2);
      expect(retries.every((request) => request.body === "")).toBe(true);
      expect(
        retries.every((request) => request.headers["idempotency-key"]),
      ).toBe(true);
      expect(retries[1]?.headers["idempotency-key"]).toBe(
        retries[0]?.headers["idempotency-key"],
      );

      revoked = true;
      await page.evaluate(() =>
        document.dispatchEvent(new Event("visibilitychange")),
      );
      await page
        .getByText("You can no longer see the table or list of this rule.")
        .waitFor();
      await page
        .getByText("Stopped because access ended or the rule was turned off.")
        .first()
        .waitFor();
      for (const hidden of [
        "Milk",
        "Pantry → Shopping",
        "Did not work because of a temporary problem.",
        "The item may already be on the list.",
        "An item that is already on the list is not added twice.",
        "Trying again.",
        "Waiting.",
      ])
        expect(await page.getByText(hidden).count(), hidden).toBe(0);
      expect(
        await page.getByRole("button", { name: "Try again" }).count(),
      ).toBe(0);
      expect(await page.locator("time").count()).toBe(0);
      expect(errors).toEqual([]);
      await page.close();
    } finally {
      await browser.close();
      await backend.close();
    }
  },
);

for (const [name, textScale, fits] of [
  ["hub_web_touch_targets_at_390", undefined, false],
  ["hub_web_large_text_fits_at_390", 2, true],
] as const) {
  test.skipIf(!built)(name, async () => {
    const bundle = workflowsBundle();
    const hostPage = workflowsHost(bundle, {
      ...(textScale === undefined ? {} : { textScale }),
    });
    const rules = [offRule, onRule];
    const backend = await startBackend({
      hostPage,
      api: ({ method, path }) => {
        for (const file of bundle.files)
          if (path === "/ui/modules/workflows/" + file)
            return {
              body: readFileSync(join(dist, file)),
              type: file.endsWith(".js") ? "text/javascript" : "text/css",
            };
        return pantryApi(rules, [breadRun])({ method, path });
      },
    });
    const browser = await chromium.launch();
    try {
      const { page, errors } = await openFilesHost(
        browser,
        backend,
        COMPACT,
      );
      await page.getByRole("heading", { name: "Workflows" }).waitFor();
      if (textScale === 2)
        expect(
          await page
            .locator("h1")
            .evaluate((el) => Number.parseFloat(getComputedStyle(el).fontSize)),
        ).toBeGreaterThanOrEqual(40);
      const minimum = await touchTarget(page);
      expect(minimum).toBeGreaterThanOrEqual(44);
      await visitWorkflowScreens(page, {
        minimum,
        fits,
        shots: textScale === undefined ? shots : undefined,
      });
      expect(errors).toEqual([]);
      await page.close();
    } finally {
      await browser.close();
      await backend.close();
    }
  });
}
