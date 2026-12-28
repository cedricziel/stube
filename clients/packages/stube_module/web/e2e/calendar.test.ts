import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium, type Page } from "playwright";
import { expect, test } from "vitest";
import { SHELL_DIST, startBackend } from "./backend.ts";
import { openFilesHost } from "./files-host.ts";
import { hostScript, renderHostPage } from "./render-host-page.ts";

const root = new URL("../../../../../", import.meta.url).pathname;
const dist = join(root, "server/crates/stube-calendar/web/dist");
const manifest = join(dist, "stube-bundle.json");

/** A time as the server answers it: by the clocks of the zone that was asked for. */
function local(iso: string, timeZone: string): string {
  const wall = new Date(iso)
    .toLocaleString("sv-SE", { timeZone })
    .replace(" ", "T");
  const minutes = (Date.parse(wall + "Z") - Date.parse(iso)) / 60_000;
  const two = (n: number) => String(n).padStart(2, "0");
  return (
    wall +
    (minutes < 0 ? "-" : "+") +
    two(Math.floor(Math.abs(minutes) / 60)) +
    ":" +
    two(Math.abs(minutes) % 60)
  );
}

/** Goes to March 2027, from whatever month it is now. */
async function openMarch(page: Page) {
  await page.getByRole("grid").waitFor();
  const now = new Date();
  const months = (2027 - now.getFullYear()) * 12 + 2 - now.getMonth();
  const button = page.getByRole("button", {
    name: months < 0 ? "Previous month" : "Next month",
  });
  for (let n = 0; n < Math.abs(months); n++) await button.click();
  await page.getByRole("heading", { name: "March 2027" }).first().waitFor();
}

test.skipIf(
  !existsSync(manifest) || !existsSync(join(SHELL_DIST, "importmap.json")),
)("Hub mounts Calendar and drops revoked pickups", async () => {
  const bundle = JSON.parse(readFileSync(manifest, "utf8")) as {
    entry: string;
    css: string[];
    contract: string;
  };
  const at = (name: string) => "/ui/modules/calendar/" + name;
  const hostPage = renderHostPage({
    bridge: hostScript(),
    importMap: JSON.parse(
      readFileSync(join(SHELL_DIST, "importmap.json"), "utf8"),
    ).imports,
    config: {
      contractVersion: "1.3.0",
      module: { id: "calendar", version: "0.1.0" },
      bundle: {
        entry: at(bundle.entry),
        css: bundle.css.map(at),
        contract: bundle.contract,
      },
      route: "/agenda",
      theme: { scheme: "light", contrast: "normal", reducedMotion: false },
    },
  }).html;
  const id = "0190aa00-0000-7000-8000-000000000001";
  let ical = readFileSync(join(root, "docs/calendar/pickup.ics"), "utf8");
  let revoked = false;
  const backend = await startBackend({
    hostPage,
    api: ({ path, method, headers, body }) => {
      for (const asset of [bundle.entry, ...bundle.css]) {
        if (path === at(asset))
          return {
            body: readFileSync(join(dist, asset)),
            type: asset.endsWith(".js") ? "text/javascript" : "text/css",
          };
      }
      if (revoked)
        return {
          status: 403,
          body: { title: "Access revoked" },
          type: "application/problem+json",
        };
      if (path.startsWith("/api/calendar/v1/occurrences")) {
        const query = new URL(path, "http://stube.test").searchParams;
        const zone = query.get("time_zone") ?? "";
        const moved = ical.includes("RECURRENCE-ID");
        const items = [
          "2027-03-21T08:00:00Z",
          moved ? "2027-03-28T09:00:00Z" : "2027-03-28T07:00:00Z",
          "2027-04-04T07:00:00Z",
        ]
          .map((start, n) => ({
            id: "stube:calendar:event:" + id,
            etag: '"tag"',
            title: "Practice pickup",
            place: null,
            start: local(start, zone),
            end: local(start.replace(":00:00Z", ":30:00Z"), zone),
            all_day: false,
            repeats: true,
            changed: moved && n === 1,
            recurrence_id: String(n),
            too_often: false,
          }))
          .filter(
            (item) =>
              item.start >= (query.get("from") ?? "") &&
              item.start < (query.get("to") ?? ""),
          );
        return { body: { items, next_cursor: null, incomplete: false } };
      }
      if (path === "/api/calendar/v1/events/" + id && method === "PUT") {
        if (headers["if-match"] !== '"tag"' || !headers["idempotency-key"])
          return { status: 412 };
        ical = (JSON.parse(body) as { ical: string }).ical;
        return { body: { etag: '"updated"' } };
      }
      if (path === "/api/calendar/v1/events/" + id)
        return { body: { ical, etag: '"tag"' } };
      return undefined;
    },
  });
  const browser = await chromium.launch();
  try {
    const berlin = await openFilesHost(browser, backend, {
      width: 390,
      height: 820,
      timezoneId: "Europe/Berlin",
    });
    const { page, errors } = await openFilesHost(browser, backend, {
      width: 360,
      height: 740,
    });
    const day = (page: Page, name: RegExp) =>
      page.getByRole("gridcell").getByRole("button", { name });
    const pickup = day(page, /March 28, 2027, 1 event/);
    const device = await page.context().newCDPSession(page);
    await device.send("Emulation.setTimezoneOverride", {
      timezoneId: "America/New_York",
    });
    await openMarch(berlin.page);
    await day(berlin.page, /March 28, 2027, 1 event/).click();
    await berlin.page
      .getByRole("button", { name: /^Move Practice pickup/ })
      .click();
    await berlin.page.getByLabel("Start (HH:MM)").fill("11:00");
    await berlin.page.getByLabel("End (HH:MM)").fill("11:30");
    await berlin.page.getByText("Move this occurrence").click();
    await berlin.page.getByText("Changed", { exact: true }).waitFor();
    expect(await berlin.page.locator("time").textContent()).toContain("11:00");
    // The same day in New York, with one stop in the month and arrow keys to the others.
    await openMarch(page);
    await page.getByRole("button", { name: "Refresh" }).click();
    await pickup.click();
    await page.getByText("Changed", { exact: true }).waitFor({ timeout: 5000 });
    expect(await page.locator("time").allTextContents()).toEqual([
      expect.stringContaining("5:00"),
    ]);
    await page.keyboard.press("ArrowUp");
    expect(await page.locator("time").allTextContents()).toEqual([
      expect.stringContaining("4:00"),
    ]);
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowDown");
    await day(page, /April 4, 2027, 1 event/).waitFor();
    expect(await page.locator("time").allTextContents()).toEqual([
      expect.stringContaining("3:00"),
    ]);
    const section = page.locator("section").first();
    expect(
      await section.evaluate((el) => el.scrollWidth - el.clientWidth),
    ).toBe(0);
    await device.send("Emulation.setTimezoneOverride", {
      timezoneId: "Europe/Berlin",
    });
    await page.getByRole("button", { name: "Refresh" }).click();
    await page
      .getByText(/Local time .*Europe\/Berlin/)
      .waitFor({ timeout: 5000 });
    expect(await page.locator("time").textContent()).toContain("9:00");
    expect(berlin.errors).toEqual([]);
    revoked = true;
    await page.getByRole("button", { name: "Refresh" }).click();
    await page.getByText("Access revoked").waitFor({ timeout: 5000 });
    expect(await page.getByText("Practice pickup").count()).toBe(0);
    expect(await page.getByRole("grid").count()).toBe(0);
    expect(errors).toEqual([]);
  } finally {
    await browser.close();
    await backend.close();
  }
});
