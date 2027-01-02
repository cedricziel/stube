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
  await page.getByText("Month", { exact: true }).click();
  await page.getByRole("grid").waitFor();
  // The page's clock: near midnight its time zone can be in another month than this process.
  const months = await page.evaluate(() => {
    const now = new Date();
    return (2027 - now.getFullYear()) * 12 + 2 - now.getMonth();
  });
  const button = page.getByRole("button", {
    name: months < 0 ? "Previous month" : "Next month",
  });
  for (let n = 0; n < Math.abs(months); n++) await button.click();
  await page.getByRole("heading", { name: "Mar 2027" }).first().waitFor();
}

test.skipIf(
  !existsSync(manifest) || !existsSync(join(SHELL_DIST, "importmap.json")),
)("changes one day inside Hub", async () => {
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
  const shared = "stube:calendar:calendar:" + id;
  const own = "stube:calendar:calendar:0190aa00-0000-7000-8000-000000000002";
  let moved = false;
  let taken: unknown;
  let change: Record<string, unknown> | undefined;
  let losing = false;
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
        const items = [
          "2027-03-21T08:00:00Z",
          moved ? "2027-03-28T09:00:00Z" : "2027-03-28T07:00:00Z",
          "2027-04-04T07:00:00Z",
        ]
          .map((start, n) => ({
            id: "stube:calendar:event:" + id,
            calendar: taken ? own : shared,
            etag: '"tag"',
            title: "Practice pickup",
            place: null,
            start: local(start, zone),
            end: local(start.replace(":00:00Z", ":30:00Z"), zone),
            all_day: false,
            repeats: true,
            first: n === 0,
            changed: moved && n === 1,
            recurrence_id: `day-${String(n)}`,
            too_often: false,
          }))
          .filter(
            (item) =>
              item.start >= (query.get("from") ?? "") &&
              item.start < (query.get("to") ?? ""),
          );
        return { body: { items, next_cursor: null, incomplete: false } };
      }
      if (path === "/api/calendar/v1/calendars")
        return {
          body: {
            items: [
              { id: shared, kind: "shared", can_change: true, seen_by: "household", name: "Household", colour: "blue", events: 7 },
              { id: own, kind: "private", can_change: true, seen_by: "you", name: "Private", colour: "teal", events: 2 },
            ],
          },
        };
      const event = new URL(path, "http://stube.test");
      if (event.pathname === `/api/calendar/v1/events/${id}/move`) {
        if (method !== "POST" || headers["if-match"] !== '"tag"')
          return { status: 412 };
        taken = JSON.parse(body);
        return { body: { id: "stube:calendar:event:" + id, calendar: own, etag: '"tag"' } };
      }
      if (event.pathname !== "/api/calendar/v1/events/" + id) return undefined;
      if (method === "PATCH") {
        if (headers["if-match"] !== '"tag"' || !headers["idempotency-key"])
          return { status: 412 };
        if (losing)
          return {
            status: 409,
            body: { title: "Changed days", changed_days: 1 },
            type: "application/problem+json",
          };
        change = JSON.parse(body) as Record<string, unknown>;
        moved = true;
        return { body: { id, etag: '"updated"', event: null } };
      }
      const berlinTime = (time: string) => ({
        date_time: `2027-03-28T${time}:00`,
        time_zone: "Europe/Berlin",
      });
      return {
        body: {
          ical: "",
          etag: '"tag"',
          has_reminder: true,
          event: {
            calendar: taken ? own : shared,
            title: "Practice pickup",
            start: berlinTime("09:00"),
            end: berlinTime("09:30"),
            repeat: null,
            location: null,
            notes: null,
          },
        },
      };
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
    const press = (name: string) =>
      berlin.page.getByRole("button", { name, exact: true }).click();
    await press("Practice pickup");
    // It opens to be read, and "Edit" asks for which days.
    await berlin.page.getByRole("article", { name: "Practice pickup" }).waitFor();
    await press("Edit");
    await press("Only this day");
    await berlin.page.getByText("Only Sunday, March 28, 2027").waitFor();
    await berlin.page.getByLabel("Starts at").fill("11:00");
    // Android's Back: Hub tells the module that the route before the form is current.
    const back = () =>
      berlin.page.evaluate(() => {
        (
          window as unknown as {
            __stubeBridgePush: (type: string, payload: object) => void;
          }
        ).__stubeBridgePush("route", { path: "/agenda" });
      });
    const question = berlin.page.getByRole("dialog", {
      name: "Discard what you entered?",
    });
    await back();
    await question.waitFor();
    await press("Keep editing");
    expect(await berlin.page.getByLabel("Starts at").inputValue()).toBe(
      "11:00",
    );
    await press("Save");
    await press("Close");
    await berlin.page.getByText("Changed", { exact: true }).waitFor();
    expect(await berlin.page.locator("time").textContent()).toContain("11:00");
    expect(change).toEqual({
      start: { date_time: "2027-03-28T11:00:00", time_zone: "Europe/Berlin" },
      end: { date_time: "2027-03-28T11:30:00", time_zone: "Europe/Berlin" },
      recurrence_id: "day-1",
    });
    const refresh = async () => {
      await page.getByRole("button", { name: "More actions" }).click();
      await page.getByRole("menuitem", { name: "Refresh" }).click();
    };
    // The same day in New York, with one stop in the month and arrow keys to the others.
    await openMarch(page);
    await refresh();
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
    await refresh();
    await page
      .getByText(/Local time .*Europe\/Berlin/)
      .waitFor({ timeout: 5000 });
    expect(await page.locator("time").textContent()).toContain("9:00");
    // From this day on: the form is about the series, and Back closes the question first.
    await press("Practice pickup");
    await press("Edit");
    await press("This and all following days");
    await berlin.page.getByText(/^This and all following days, from Sunday, March 28, 2027/).waitFor();
    await berlin.page.getByLabel("Title").fill("Walk home");
    losing = true;
    await press("Save");
    await berlin.page.getByRole("dialog", { name: "Lose 1 changed day?" }).waitFor();
    await back();
    await berlin.page.getByRole("dialog").waitFor({ state: "detached" });
    expect(await berlin.page.getByLabel("Title").inputValue()).toBe("Walk home");
    losing = false;
    await press("Save");
    await press("Close");
    await day(berlin.page, /March 28, 2027, 1 event/).waitFor();
    expect(change).toEqual({
      title: "Walk home",
      recurrence_id: "day-1",
      and_following: true,
    });
    // The whole series goes to the private calendar.
    await press("Practice pickup");
    await press("Edit");
    await press("All days");
    await press("Move to Private");
    const move = berlin.page.getByRole("dialog");
    await move.getByText("The others will no longer see it.").waitFor();
    await move.getByRole("button", { name: "Move to Private" }).click();
    await press("Close");
    // Month names the calendars of each day, but only to screen readers.
    await berlin.page.getByText("Private", { exact: true }).filter({ visible: true }).first().waitFor();
    expect(taken).toEqual({ calendar: own });
    // Hiding a calendar counts at once, and Back closes the panel before it leaves Calendar.
    await press("Calendars");
    const panel = berlin.page.getByRole("dialog", { name: "Calendars" });
    await panel.getByRole("checkbox", { name: "Private" }).click();
    await back();
    await panel.waitFor({ state: "hidden" });
    await berlin.page.getByText("No events in the calendars you show").waitFor();
    await berlin.page.getByRole("button", { name: "Calendars, 1 hidden" }).waitFor();
    expect(berlin.errors).toEqual([]);
    revoked = true;
    await refresh();
    await page.getByText("Access revoked").waitFor({ timeout: 5000 });
    expect(await page.getByText("Practice pickup").count()).toBe(0);
    expect(await page.getByRole("grid").count()).toBe(0);
    expect(errors).toEqual([]);
  } finally {
    await browser.close();
    await backend.close();
  }
});

test.skipIf(
  !existsSync(manifest) || !existsSync(join(SHELL_DIST, "importmap.json")),
)("goes from a birthday to the contact and back", async () => {
  const bundle = JSON.parse(readFileSync(manifest, "utf8")) as {
    entry: string;
    css: string[];
    contract: string;
  };
  const at = (name: string) => "/ui/modules/calendar/" + name;
  const entry = "stube:calendar:birthdays:0190aa00-0000-7000-8000-000000000006";
  const card = "stube:contacts:card:0190aa00-0000-7000-8000-000000000041";
  const backend = await startBackend({
    hostPage: renderHostPage({
      bridge: hostScript(),
      importMap: JSON.parse(
        readFileSync(join(SHELL_DIST, "importmap.json"), "utf8"),
      ).imports,
      config: {
        contractVersion: "1.3.0",
        module: { id: "calendar", version: "0.1.0" },
        bundle: { entry: at(bundle.entry), css: bundle.css.map(at), contract: bundle.contract },
        route: "/",
        theme: { scheme: "light", contrast: "normal", reducedMotion: true },
      },
    }).html,
    api: ({ path }) => {
      for (const asset of [bundle.entry, ...bundle.css])
        if (path === at(asset))
          return {
            body: readFileSync(join(dist, asset)),
            type: asset.endsWith(".js") ? "text/javascript" : "text/css",
          };
      const item = {
        id: card, calendar: entry, etag: '"tag"', title: "Robin Example", place: null,
        start: "2027-03-17", end: "2027-03-18", all_day: true, repeats: true, first: false,
        changed: false, recurrence_id: "2027-03-17", too_often: false, birthday: { age: 40 },
      };
      if (path.startsWith("/api/calendar/v1/occurrences"))
        return { body: { items: [item], next_cursor: null, incomplete: false } };
      if (path === "/api/calendar/v1/calendars") {
        const birthdays = { id: entry, kind: "private", hidden: false, can_change: false, seen_by: "you", name: "Birthdays", colour: "pink", events: 1, birthdays: true };
        return { body: { items: [birthdays] } };
      }
      return undefined;
    },
  });
  const browser = await chromium.launch();
  try {
    let there = true;
    const { page, posted, errors } = await openFilesHost(
      browser,
      backend,
      { width: 390, height: 820 },
      ({ method }) =>
        method === "openModule" && !there
          ? { error: { code: "unavailable", message: "no" } }
          : undefined,
    );
    await page.clock.setFixedTime("2027-03-17T10:00:00Z");
    await page.reload();
    await page.getByText("Month", { exact: true }).click();
    const robin = page.getByRole("button", { name: "Robin Example" });
    await robin.click();
    const asked = () =>
      posted.filter(({ method }) => method === "openModule").map(({ args }) => args);
    await expect.poll(asked).toEqual([
      expect.objectContaining({ moduleId: "contacts", path: `/contact/${card}` }),
    ]);
    // Hub keeps this page behind the contact, so Back finds the month and the day again.
    await page.getByRole("heading", { name: "Mar 2027" }).first().waitFor();
    expect(await robin.isVisible()).toBe(true);
    expect(await page.getByRole("dialog").count()).toBe(0);
    // An older Hub opens nothing.
    there = false;
    await robin.click();
    await page.getByText("Could not open the contact “Robin Example”. Try again.").waitFor();
    expect(await robin.isVisible()).toBe(true);
    expect(errors).toEqual([]);
  } finally {
    await browser.close();
    await backend.close();
  }
});
