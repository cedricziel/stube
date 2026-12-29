import { readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium, type Browser } from "playwright";
import { afterAll, beforeAll, expect, it } from "vitest";

/**
 * Chooses a language in Settings on a real server. Runs under `scripts/live-server.py` with
 * `STUBE_LIVE_HOST=localhost`, and is skipped without it. Set `LANGUAGE_SHOTS` to a folder to
 * look at the screen.
 */
const file = process.env["STUBE_LIVE"];
const shots = process.env["LANGUAGE_SHOTS"];

let browser: Browser;
beforeAll(async () => {
  if (file) browser = await chromium.launch();
});
afterAll(() => browser?.close());

it.skipIf(!file)("the web follows the language chosen in Settings", async () => {
  const { origin, cookies } = JSON.parse(readFileSync(file ?? "", "utf8")) as {
    origin: string;
    cookies: Record<string, string>;
  };
  const context = await browser.newContext({ viewport: { width: 1000, height: 700 }, locale: "en-US" });
  // A `__Host-` cookie is accepted for an https address only; localhost gets it over http too.
  const url = origin.replace("http:", "https:");
  await context.addCookies(Object.entries(cookies).map(([name, value]) => ({ name, value, url, secure: true })));
  const page = await context.newPage();
  await page.goto(origin);
  await page.getByRole("button", { name: "Open launcher" }).click();
  await page.getByRole("option", { name: "Settings" }).or(page.getByRole("button", { name: "Settings" })).first().click();
  await page.getByRole("link", { name: "Language" }).click();
  await page.getByRole("radio", { name: "Deutsch (Sie)" }).check();
  if (shots) {
    for (const scheme of ["light", "dark"] as const) {
      await page.emulateMedia({ colorScheme: scheme });
      await page.screenshot({ path: join(shots, `desk-${scheme}.png`), animations: "disabled" });
    }
    await page.setViewportSize({ width: 390, height: 844 });
    await page.screenshot({ path: join(shots, "phone.png"), animations: "disabled" });
    await page.setViewportSize({ width: 1000, height: 700 });
  }

  const loaded = page.waitForEvent("load");
  await page.getByRole("button", { name: "Save" }).click();
  await loaded;

  const session = () =>
    page.evaluate(async () => ((await (await fetch("/bff/session")).json()) as { language: string }).language);
  expect(await session()).toBe("de-x-formal");
  const weekday = new Intl.DateTimeFormat("de", { weekday: "short" }).format();
  await page.locator("time").filter({ hasText: weekday }).first().waitFor();
  await page.getByText("In dieser Sprache sehen Sie Stube im Web.").waitFor();
  if (shots) await page.screenshot({ path: join(shots, "after.png"), animations: "disabled" });

  await page.getByRole("button", { name: /^Startmenü/ }).click();
  await page.getByRole("option", { name: "Verwaltung" }).or(page.getByRole("button", { name: "Verwaltung" })).first().click();
  const admin = page.getByRole("navigation", { name: "Verwaltung" });
  await admin.getByRole("link", { name: "Apps" }).click();
  // The server sends the German names of the apps, also of those that are off.
  await page.getByRole("switch", { name: "Dateien" }).waitFor();
  if (shots) await page.screenshot({ path: join(shots, "admin.png"), animations: "disabled" });
});
