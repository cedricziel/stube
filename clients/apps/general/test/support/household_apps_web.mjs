import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../../../../..");
const require = createRequire(
  join(root, "clients/packages/stube_module/web/package.json"),
);
const { chromium } = require("playwright");

const [command, livePath, ...args] = process.argv.slice(2);
if (!command || !livePath) {
  console.error(
    "usage: household_apps_web.mjs <publish|verify-row|verify-app-row|remove> <live.json> ...",
  );
  process.exit(2);
}

const live = JSON.parse(readFileSync(livePath, "utf8"));
const origin = live.origin;
const WAIT = 40_000;

async function openOwner(browser) {
  const context = await browser.newContext({
    viewport: { width: 1000, height: 760 },
  });
  const url = origin.replace("http:", "https:");
  await context.addCookies(
    Object.entries(live.cookies ?? {}).map(([name, value]) => ({
      name,
      value,
      url,
      secure: true,
    })),
  );
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  return { context, page, errors };
}

async function openOwnerTable(page, tableId) {
  await page.goto(`${origin}/app/tables/table/${tableId}`);
  await page
    .getByRole("button", { name: "Publish as app", exact: true })
    .or(page.getByRole("button", { name: /Remove app/ }))
    .or(page.getByRole("button", { name: /Open row/ }))
    .first()
    .waitFor({ timeout: WAIT });
}

async function publish(page, tableId, appName) {
  await page.goto(origin);
  await page
    .getByRole("button", { name: "Tables", exact: true })
    .first()
    .click();
  await page
    .getByRole("button", { name: "Inventory", exact: true })
    .waitFor({ timeout: WAIT });
  await page
    .getByRole("button", { name: "Inventory", exact: true })
    .click();
  const publishButton = page.getByRole("button", {
    name: "Publish as app",
    exact: true,
  });
  await publishButton.waitFor({ timeout: WAIT });
  await publishButton.click();
  const dialog = page.getByRole("dialog", { name: "Publish as app" });
  await dialog.waitFor({ timeout: WAIT });
  await dialog.getByLabel("App name").fill(appName);
  await dialog.getByRole("button", { name: "Publish", exact: true }).click();
  await dialog.waitFor({ state: "detached", timeout: WAIT });
  await page
    .getByRole("button", { name: /Remove app/ })
    .first()
    .waitFor({ timeout: WAIT });

  // The published entry is in the real web launcher in a fresh tab (the old
  // tab keeps its restored window in session storage).
  const home = await page.context().newPage();
  try {
    await home.goto(origin);
    await home
      .getByRole("button", { name: appName, exact: true })
      .first()
      .waitFor({ timeout: WAIT });
  } finally {
    await home.close();
  }
}

async function rowLocation(page, rowName) {
  const open = page
    .getByRole("button", { name: new RegExp(`Open row.*${escape(rowName)}`) })
    .first();
  await open.waitFor({ timeout: WAIT });
  await open.click();
  const dialog = page.getByRole("dialog", { name: "Row details" });
  await dialog.waitFor({ timeout: WAIT });
  const name = await dialog.getByLabel("Name").inputValue();
  const location = await dialog.getByLabel("Location").inputValue();
  if (name !== rowName) {
    throw new Error(
      `web row Name was ${JSON.stringify(name)}, expected ${JSON.stringify(rowName)}`,
    );
  }
  return { dialog, location };
}

async function verifyRow(page, tableId, rowName, expected) {
  await openOwnerTable(page, tableId);
  const { dialog, location } = await rowLocation(page, rowName);
  if (location !== expected) {
    throw new Error(
      `web row Location was ${JSON.stringify(location)}, expected ${JSON.stringify(expected)}`,
    );
  }
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
}

async function verifyAppRow(page, appId, rowName, expected) {
  await page.goto(`${origin}/app/tables/app/${appId}`);
  await page
    .getByRole("button", { name: /Open row/ })
    .first()
    .waitFor({ timeout: WAIT });
  const { dialog, location } = await rowLocation(page, rowName);
  if (location !== expected) {
    throw new Error(
      `web app row Location was ${JSON.stringify(location)}, expected ${JSON.stringify(expected)}`,
    );
  }
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
}

async function remove(page, tableId, appName) {
  await openOwnerTable(page, tableId);
  const trigger = page
    .getByRole("button", { name: new RegExp(`Remove app.*${escape(appName)}`) })
    .first();
  await trigger.waitFor({ timeout: WAIT });
  await trigger.click();
  const dialog = page.getByRole("dialog");
  await dialog.waitFor({ timeout: WAIT });
  await dialog
    .getByRole("button", { name: "Remove app", exact: true })
    .click();
  await dialog.waitFor({ state: "detached", timeout: WAIT });
  await page
    .getByRole("button", { name: "Publish as app", exact: true })
    .waitFor({ timeout: WAIT });
}

function escape(value) {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

const browser = await chromium.launch();
try {
  const { context, page, errors } = await openOwner(browser);
  try {
    switch (command) {
      case "publish":
        await publish(page, args[0], args[1]);
        break;
      case "verify-row":
        await verifyRow(page, args[0], args[1], args[2]);
        break;
      case "verify-app-row":
        await verifyAppRow(page, args[0], args[1], args[2]);
        break;
      case "remove":
        await remove(page, args[0], args[1]);
        break;
      default:
        throw new Error(`unknown command: ${command}`);
    }
    if (errors.length > 0) {
      throw new Error(`web page errors: ${errors.join("; ")}`);
    }
  } finally {
    await context.close();
  }
} finally {
  await browser.close();
}
