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
