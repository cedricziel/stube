import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright";
import { expect, test } from "vitest";
import { SHELL_DIST, startBackend } from "./backend.ts";
import { openFilesHost } from "./files-host.ts";
import { hostScript, renderHostPage } from "./render-host-page.ts";

const root = new URL("../../../../../", import.meta.url).pathname;
const dist = join(root, "server/crates/stube-calendar/web/dist");
const manifest = join(dist, "stube-bundle.json");

test.skipIf(!existsSync(manifest) || !existsSync(join(SHELL_DIST, "importmap.json")))("Hub mounts Calendar and drops revoked pickups", async () => {
  const bundle = JSON.parse(readFileSync(manifest, "utf8")) as { entry: string; css: string[]; contract: string };
  const at = (name: string) => "/ui/modules/calendar/" + name;
  const hostPage = renderHostPage({
    bridge: hostScript(),
    importMap: JSON.parse(readFileSync(join(SHELL_DIST, "importmap.json"), "utf8")).imports,
    config: {
      contractVersion: "1.3.0",
      module: { id: "calendar", version: "0.1.0" },
      bundle: { entry: at(bundle.entry), css: bundle.css.map(at), contract: bundle.contract },
      route: "/agenda",
      theme: { scheme: "light", contrast: "normal", reducedMotion: false },
    },
  }).html;
  const id = "0190aa00-0000-7000-8000-000000000001";
  let ical = readFileSync(join(root, "docs/calendar/pickup.ics"), "utf8");
  let revoked = false;
  const backend = await startBackend({ hostPage, api: ({ path, method, headers, body }) => {
    for (const asset of [bundle.entry, ...bundle.css]) {
      if (path === at(asset)) return { body: readFileSync(join(dist, asset)), type: asset.endsWith(".js") ? "text/javascript" : "text/css" };
    }
    if (revoked) return { status: 403, body: { title: "Access revoked" }, type: "application/problem+json" };
    if (path === "/api/calendar/v1/events") return { body: { ids: ["stube:calendar:event:" + id] } };
    if (path === "/api/calendar/v1/events/" + id && method === "PUT") {
      if (headers["if-match"] !== '"tag"' || !headers["idempotency-key"]) return { status: 412 };
      ical = (JSON.parse(body) as { ical: string }).ical;
      return { body: { etag: '"updated"' } };
    }
    if (path === "/api/calendar/v1/events/" + id) return { body: { ical, etag: '"tag"' } };
    return undefined;
  }});
  const browser = await chromium.launch();
  try {
    const berlin = await openFilesHost(browser, backend, { width: 390, height: 820, timezoneId: "Europe/Berlin" });
    const { page, errors } = await openFilesHost(browser, backend, { width: 360, height: 740 });
    await page.locator("time").nth(2).waitFor();
    const device = await page.context().newCDPSession(page);
    await device.send("Emulation.setTimezoneOverride", { timezoneId: "America/New_York" });
    await berlin.page.getByRole("button", { name: /Move Practice pickup/ }).nth(1).click();
    await berlin.page.getByLabel("Start (HH:MM)").fill("11:00");
    await berlin.page.getByLabel("End (HH:MM)").fill("11:30");
    await berlin.page.getByText("Move this occurrence").click();
    await berlin.page.getByText("Moved", { exact: true }).waitFor();
    expect((await berlin.page.locator("time").allTextContents())[1]).toContain("11:00");
    await page.getByRole("button", { name: "Refresh" }).click();
    await page.getByText("Moved", { exact: true }).waitFor({ timeout: 5000 });
    expect(await page.getByText("Practice pickup").count()).toBe(3);
    expect(await page.locator("time").allTextContents()).toEqual([
      expect.stringContaining("4:00"), expect.stringContaining("5:00"), expect.stringContaining("3:00"),
    ]);
    await device.send("Emulation.setTimezoneOverride", { timezoneId: "Europe/Berlin" });
    await page.getByRole("button", { name: "Refresh" }).click();
    await page.getByText(/Local time .*Europe\/Berlin/).waitFor({ timeout: 5000 });
    expect((await page.locator("time").allTextContents())[1]).toContain("11:00");
    expect(berlin.errors).toEqual([]);
    revoked = true;
    await page.getByRole("button", { name: "Refresh" }).click();
    await page.getByText("Access revoked").waitFor({ timeout: 5000 });
    expect(await page.getByText("Practice pickup").count()).toBe(0);
    expect(errors).toEqual([]);
  } finally {
    await browser.close();
    await backend.close();
  }
});
