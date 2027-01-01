import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright";
import { expect, test } from "vitest";
import { SHELL_DIST, startBackend } from "./backend.ts";
import { openFilesHost } from "./files-host.ts";
import { hostScript, renderHostPage } from "./render-host-page.ts";

const root = new URL("../../../../../", import.meta.url).pathname;
const dist = join(root, "server/crates/stube-calendar/web/dist");
const manifest = join(dist, "stube-bundle.json");
const built =
  existsSync(manifest) && existsSync(join(SHELL_DIST, "importmap.json"));

const HOUSEHOLD = "stube:calendar:calendar:0190aa00-0000-7000-8000-000000000001";
const PRIVATE = "stube:calendar:calendar:0190aa00-0000-7000-8000-000000000002";
const at = (name: string) => "/ui/modules/calendar/" + name;

function calendarPageIn(locale: string, scheme = "light"): string {
  const bundle = JSON.parse(readFileSync(manifest, "utf8")) as {
    entry: string;
    css: string[];
    contract: string;
  };
  return renderHostPage({
    bridge: hostScript(),
    importMap: (
      JSON.parse(readFileSync(join(SHELL_DIST, "importmap.json"), "utf8")) as {
        imports: Record<string, string>;
      }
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
      locale,
      theme: { scheme, contrast: "normal", reducedMotion: true },
    },
  }).html;
}

function calendarAsset(path: string) {
  const prefix = at("");
  if (!path.startsWith(prefix) || path.includes("..")) return undefined;
  const file = path.slice(prefix.length);
  return {
    body: readFileSync(join(dist, file)),
    type: file.endsWith(".js") ? "text/javascript" : "text/css",
  };
}

const keptAt = "2027-01-02T13:05:00Z";
const restorableUntil = "2027-02-01T13:05:00Z";
const deletions = [
  {
    id: "0190aa00-0000-7000-8000-000000000011",
    name: "Choir practice",
    reason: "deleted",
    kept_at: keptAt,
    restorable_until: restorableUntil,
    starts_at: "2027-03-17",
  },
  {
    id: "0190aa00-0000-7000-8000-000000000012",
    name: "Dentist",
    reason: "replaced",
    kept_at: keptAt,
    restorable_until: restorableUntil,
    starts_at: "2027-03-16T13:30:00Z",
  },
];

const calendars = {
  body: {
    items: [
      {
        id: HOUSEHOLD,
        kind: "shared",
        hidden: false,
        can_change: true,
        seen_by: "household",
        name: "Household",
        colour: "blue",
        events: 1,
      },
      {
        id: PRIVATE,
        kind: "private",
        hidden: false,
        can_change: true,
        seen_by: "you",
        name: "Private",
        colour: "teal",
        events: 0,
      },
    ],
  },
};

const event = {
  id: "stube:calendar:event:0190aa00-0000-7000-8000-000000000021",
  calendar: HOUSEHOLD,
  etag: '"tag"',
  title: "Choir practice",
  place: null,
  start: "2027-03-17T18:30:00+01:00",
  end: "2027-03-17T20:00:00+01:00",
  all_day: false,
  repeats: false,
  first: false,
  changed: false,
  recurrence_id: null,
  too_often: false,
};

test.skipIf(!built)(
  "restores a deleted event from Recently deleted inside Hub",
  async () => {
    let restored = false;
    const backend = await startBackend({
      hostPage: calendarPageIn("en-GB"),
      api: ({ path, method }) => {
        const asset = calendarAsset(path);
        if (asset) return asset;
        const { pathname } = new URL(path, "http://stube.test");
        if (pathname === "/api/calendar/v1/calendars")
          return { body: calendars.body };
        if (pathname === "/api/calendar/v1/occurrences")
          return {
            body: {
              items: restored ? [event] : [],
              next_cursor: null,
              incomplete: false,
            },
          };
        if (
          pathname ===
          `/api/calendar/v1/calendars/${HOUSEHOLD.slice(-36)}/deletions`
        )
          return { body: { items: deletions, next_cursor: null } };
        if (
          method === "POST" &&
          pathname ===
            `/api/calendar/v1/calendars/${HOUSEHOLD.slice(-36)}/deletions/${deletions[0]?.id ?? ""}/restore`
        ) {
          restored = true;
          return {
            body: {
              id: event.id,
              etag: '"restored"',
              calendar: HOUSEHOLD,
              ical: "",
              event: null,
              has_reminder: false,
            },
          };
        }
        return undefined;
      },
    });
    const browser = await chromium.launch();
    try {
      const { page, errors } = await openFilesHost(browser, backend, {
        width: 360,
        height: 740,
        timezoneId: "Europe/Berlin",
      });
      await page.clock.setFixedTime("2027-03-17T10:00:00+01:00");
      await page.reload();
      await page.getByRole("button", { name: "Calendars" }).click();
      const panel = page.getByRole("dialog", { name: "Calendars" });
      await panel.getByRole("button", { name: "More for Household" }).click();
      await page.getByRole("menuitem", { name: "Recently deleted" }).click();
      const dialog = page.getByRole("dialog", { name: "Recently deleted" });
      await dialog.getByText("Choir practice").waitFor();
      await dialog.getByText("Version before the change").waitFor();
      expect(
        await page.evaluate(() => document.documentElement.scrollWidth),
      ).toBeLessThanOrEqual(360);
      await dialog
        .getByRole("button", { name: "Restore Choir practice" })
        .click();
      await dialog.waitFor({ state: "detached" });
      await page
        .getByRole("button", { name: /^Choir practice/ })
        .first()
        .waitFor();
      expect(restored).toBe(true);
      const post = backend.requests.find(({ method }) => method === "POST");
      expect(post?.path).toBe(
        `/api/calendar/v1/calendars/${HOUSEHOLD.slice(-36)}/deletions/${deletions[0]?.id ?? ""}/restore`,
      );
      expect(post?.headers["idempotency-key"]).toBeTruthy();
      expect(
        await page.evaluate(() => document.documentElement.scrollWidth),
      ).toBeLessThanOrEqual(360);
      expect(errors).toEqual([]);
    } finally {
      await browser.close();
      await backend.close();
    }
  },
);

const deletedShots = process.env["CALENDAR_DELETED_SHOTS"];
/** The folder with the pictures of the calendar guide. */
const shots = process.env["CALENDAR_SHOTS"];

test.skipIf(!built || !(deletedShots || shots))(
  "draws the recently deleted event screens for review",
  async () => {
    if (deletedShots) mkdirSync(deletedShots, { recursive: true });
    if (shots) mkdirSync(shots, { recursive: true });
    const browser = await chromium.launch();
    try {
      for (const scheme of ["light", "dark"] as const) {
        for (const locale of ["en-GB", "de"] as const) {
          for (const width of [1000, 360]) {
            for (const state of ["list", "question", "empty"] as const) {
              const german = locale === "de";
              const backend = await startBackend({
                hostPage: calendarPageIn(locale, scheme),
                api: ({ path }) => {
                  const asset = calendarAsset(path);
                  if (asset) return asset;
                  const { pathname } = new URL(path, "http://stube.test");
                  if (pathname === "/api/calendar/v1/calendars")
                    return { body: calendars.body };
                  if (pathname === "/api/calendar/v1/occurrences")
                    return {
                      body: { items: [], next_cursor: null, incomplete: false },
                    };
                  if (
                    pathname ===
                    `/api/calendar/v1/calendars/${HOUSEHOLD.slice(-36)}/deletions`
                  )
                    return {
                      body: {
                        items: state === "empty" ? [] : deletions,
                        next_cursor: null,
                      },
                    };
                  return undefined;
                },
              });
              try {
                const { page, errors } = await openFilesHost(browser, backend, {
                  width,
                  height: 740,
                  timezoneId: "Europe/Berlin",
                });
                await page.clock.setFixedTime("2027-03-17T10:00:00+01:00");
                await page.reload();
                await page
                  .getByRole("button", {
                    name: german ? "Weitere Aktionen" : "More actions",
                  })
                  .waitFor();
                const more = page.getByRole("button", {
                  name: german ? "Mehr zu Haushalt" : "More for Household",
                });
                if ((await more.count()) === 0)
                  await page
                    .getByRole("button", {
                      name: german ? /^Kalender/ : /^Calendars/,
                    })
                    .click();
                await more.click();
                await page
                  .getByRole("menuitem", {
                    name: german ? "Zuletzt gelöscht" : "Recently deleted",
                  })
                  .click();
                const dialog = page.getByRole("dialog", {
                  name: german ? "Zuletzt gelöscht" : "Recently deleted",
                });
                if (state === "empty") {
                  await dialog
                    .getByText(
                      german
                        ? "In den letzten 30 Tagen wurde aus diesem Kalender nichts gelöscht oder ersetzt."
                        : "Nothing was deleted or replaced in this calendar in the last 30 days.",
                    )
                    .waitFor();
                } else {
                  await dialog
                    .getByText(
                      german
                        ? "Fassung vor der Änderung am 2. Januar, 14:05. Termin am 16. März. Bis 1. Februar."
                        : "Version before the change on 2 January, 14:05. Event on 16 March. Until 1 February.",
                    )
                    .waitFor();
                  if (state === "question") {
                    await dialog
                      .getByRole("button", {
                        name: german ? "Dentist wiederherstellen" : "Restore Dentist",
                      })
                      .click();
                    await page
                      .getByRole("dialog", {
                        name: german
                          ? "Frühere Fassung von „Dentist“ wiederherstellen?"
                          : "Restore the earlier version of “Dentist”?",
                      })
                      .waitFor();
                  }
                }
                const phone = width === 360;
                if (deletedShots)
                  await page.screenshot({
                    path: join(
                      deletedShots,
                      `${state}-${phone ? "360" : "desktop"}-${german ? "de" : "en"}-${scheme}.png`,
                    ),
                    animations: "disabled",
                  });
                if (
                  shots &&
                  state === "list" &&
                  !german &&
                  scheme === "light"
                )
                  await page.screenshot({
                    path: join(
                      shots,
                      phone
                        ? "recently-deleted-phone.png"
                        : "recently-deleted.png",
                    ),
                    animations: "disabled",
                  });
                expect(errors).toEqual([]);
              } finally {
                await backend.close();
              }
            }
          }
        }
      }
    } finally {
      await browser.close();
    }
  },
  180_000,
);
