import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright";
import { expect, test } from "vitest";
import { CSRF_TOKEN, SESSION, SHELL_DIST, startBackend } from "./backend.ts";
import { openFilesHost } from "./files-host.ts";
import { hostScript, renderHostPage } from "./render-host-page.ts";

// CALENDAR_SHOTS=<dir> saves the picture of the form for docs/calendar/README.md.
const shots = process.env["CALENDAR_SHOTS"];
const root = new URL("../../../../../", import.meta.url).pathname;
const dist = join(root, "server/crates/stube-calendar/web/dist");
const manifest = join(dist, "stube-bundle.json");
const household =
  "stube:calendar:calendar:0190aa00-0000-7000-8000-000000000001";
const own = "stube:calendar:calendar:0190aa00-0000-7000-8000-000000000002";
const school = "stube:calendar:added:0190aa00-0000-7000-8000-000000000003";
const event = "stube:calendar:event:0190aa00-0000-7000-8000-000000000010";
const address = "https://school.example/calendar.ics";
const waiting = {
  id: school,
  kind: "added",
  hidden: false,
  owner: SESSION.account_id,
  can_change: false,
  seen_by: "you",
  name: "School",
  colour: "pink",
  events: 0,
  subscription: { state: "waiting", refreshed_at: null },
};
const current = {
  ...waiting,
  events: 1,
  subscription: {
    state: "current",
    refreshed_at: "2027-03-17T10:00:00Z",
    server: "school.example",
  },
};
const fixed = [
  {
    id: household,
    kind: "shared",
    hidden: false,
    can_change: true,
    seen_by: "household",
    name: "Household",
    colour: "blue",
    events: 0,
  },
  {
    id: own,
    kind: "private",
    hidden: false,
    can_change: true,
    seen_by: "you",
    name: "Private",
    colour: "teal",
    events: 0,
  },
];
const trip = {
  id: event,
  calendar: school,
  etag: '"tag"',
  title: "School trip",
  place: "Museum",
  start: "2027-03-17T11:00:00+01:00",
  end: "2027-03-17T12:00:00+01:00",
  all_day: false,
  repeats: false,
  first: false,
  changed: false,
  recurrence_id: null,
  too_often: false,
};

test.skipIf(
  !existsSync(manifest) || !existsSync(join(SHELL_DIST, "importmap.json")),
)("subscribes and sees the event without leaving Hub", async () => {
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
      contractVersion: "1.6.0",
      module: { id: "calendar", version: "0.1.0" },
      bundle: {
        entry: at(bundle.entry),
        css: bundle.css.map(at),
        contract: bundle.contract,
      },
      route: "/",
      locale: "en-GB",
      theme: { scheme: "light", contrast: "normal", reducedMotion: true },
    },
  }).html;
  let created = false;
  let polls = 0;
  const backend = await startBackend({
    hostPage,
    api: ({ method, path }) => {
      for (const asset of [bundle.entry, ...bundle.css])
        if (path === at(asset))
          return {
            body: readFileSync(join(dist, asset)),
            type: asset.endsWith(".js") ? "text/javascript" : "text/css",
          };
      const url = new URL(path, "http://stube.test");
      if (url.pathname === "/api/calendar/v1/calendars" && method === "GET") {
        if (!created) return { body: { items: fixed } };
        polls++;
        return {
          body: {
            items: [...fixed, polls === 1 ? waiting : current],
          },
        };
      }
      if (url.pathname === "/api/calendar/v1/occurrences") {
        const from = url.searchParams.get("from") ?? "";
        const to = url.searchParams.get("to") ?? "";
        return {
          body: {
            items:
              created && polls > 1 && trip.end > from && trip.start < to
                ? [trip]
                : [],
            next_cursor: null,
            incomplete: false,
          },
        };
      }
      if (
        url.pathname === "/api/calendar/v1/subscriptions" &&
        method === "POST"
      ) {
        created = true;
        return { status: 201, body: waiting };
      }
      return undefined;
    },
  });
  const browser = await chromium.launch();
  try {
    const { page, posted, errors } = await openFilesHost(browser, backend, {
      width: 360,
      height: 740,
      timezoneId: "Europe/Berlin",
    });
    await page.clock.setFixedTime("2027-03-17T10:00:00+01:00");
    await page.reload();
    await page.getByRole("button", { name: "Calendars", exact: true }).click();
    const panel = page.getByRole("dialog", { name: "Calendars" });
    await panel
      .getByRole("button", { name: "Subscribe to a calendar" })
      .click();
    const form = page.getByRole("form", { name: "Subscribe to a calendar" });
    await form.waitFor();
    await form.getByLabel("Address").fill(address);
    await form.getByLabel("Name").fill("School");
    await form.getByText("Pink", { exact: true }).click();
    if (shots) {
      await page.evaluate(() => document.fonts.ready.then(() => undefined));
      await page.setViewportSize({ width: 480, height: 740 });
      const box = await page.locator("[data-subscribe-page]").boundingBox();
      await page.setViewportSize({
        width: 480,
        height: Math.ceil((box?.height ?? 700) + 48),
      });
      await page.screenshot({
        path: join(shots, "subscribe-light.png"),
        animations: "disabled",
      });
      await page.setViewportSize({ width: 360, height: 740 });
    }
    expect(
      backend.requests.filter(
        ({ path }) => path === "/api/calendar/v1/subscriptions",
      ),
    ).toEqual([]);
    await form.getByRole("button", { name: "Subscribe", exact: true }).click();
    await page
      .getByRole("alert")
      .filter({ hasText: "“School” was updated." })
      .waitFor({ timeout: 10_000 });
    await page
      .getByRole("button", { name: /School trip/ })
      .first()
      .waitFor();
    expect(page.url()).toBe(`${backend.origin}/__host`);
    expect(posted.map(({ method, args }) => [method, args])).toContainEqual([
      "navigate",
      { path: "/subscribe", replace: false },
    ]);
    expect(posted.map(({ method, args }) => [method, args])).toContainEqual([
      "navigate",
      { path: "/", replace: true },
    ]);
    const sent = backend.requests.filter(
      ({ path }) => path === "/api/calendar/v1/subscriptions",
    );
    expect(sent).toHaveLength(1);
    expect(sent[0]?.status).toBe(201);
    expect(JSON.parse(sent[0]?.body ?? "{}")).toEqual({
      address,
      name: "School",
      colour: "pink",
    });
    expect(sent[0]?.headers["x-stube-csrf"]).toBe(CSRF_TOKEN);
    expect(sent[0]?.headers["idempotency-key"]).toBeTruthy();
    expect(sent[0]?.headers["sec-fetch-site"]).toBe("same-origin");
    const session = backend.requests.findIndex(
      ({ path }) => path === "/bff/session",
    );
    const post = backend.requests.findIndex(
      ({ path }) => path === "/api/calendar/v1/subscriptions",
    );
    expect(session).toBeGreaterThanOrEqual(0);
    expect(session).toBeLessThan(post);
    expect(await page.locator("body").innerText()).not.toContain(address);
    expect(polls).toBeGreaterThanOrEqual(2);
    expect(errors).toEqual([]);
  } finally {
    await browser.close();
    await backend.close();
  }
});
