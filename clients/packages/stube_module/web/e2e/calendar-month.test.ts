import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright";
import { expect, test } from "vitest";
import { SHELL_DIST, startBackend } from "./backend.ts";
import { openFilesHost } from "./files-host.ts";
import { hostScript, renderHostPage } from "./render-host-page.ts";

// CALENDAR_SHOTS=<dir> renders the pictures in docs/calendar with synthetic events.
const shots = process.env["CALENDAR_SHOTS"];
const root = new URL("../../../../../", import.meta.url).pathname;
const dist = process.env["CALENDAR_DIST"] ?? join(root, "server/crates/stube-calendar/web/dist");
const zone = "Europe/Berlin";
const calendar = (n: number) => `stube:calendar:calendar:0190aa00-0000-7000-8000-00000000000${String(n)}`;
const [HOUSEHOLD, PRIVATE] = [calendar(1), calendar(2)];
const BIRTHDAYS = "stube:calendar:birthdays:0190aa00-0000-7000-8000-000000000006";
const CLUB = "stube:calendar:added:0190aa00-0000-7000-8000-000000000003";

/** Title, day in March 2027, start and end, or none for an all-day event with its number of days. */
const EVENTS: [string, number, string?, string?, number?][] = [
  ["Bin collection", 2],
  ["Parents' evening", 4, "19:00", "20:30"],
  ["Dentist", 9, "08:15", "09:00"],
  ["Piano lesson", 10, "16:00", "16:45"],
  ["Chess evening", 11, "19:30", "21:30"],
  ["Chess evening", 25, "19:30", "21:30"],
  ["Club tournament", 13, undefined, undefined, 2],
  ["Bin collection", 16],
  ["Piano lesson", 17, "16:00", "16:45"],
  ["Football practice", 17, "17:30", "19:00"],
  ["Order birthday cake", 17, "12:00", "12:15"],
  ["Collect parcel from next door", 17, "18:00", "18:15"],
  ["Mika's birthday", 20],
  ["Practice pickup", 21, "09:00", "09:30"],
  ["Weekend at the lake", 26, undefined, undefined, 3],
  ["Practice pickup", 28, "09:00", "09:30"],
  ["Bin collection", 30],
];

test.runIf(shots && existsSync(join(SHELL_DIST, "importmap.json")))("renders the pictures for the guide", async () => {
  const bundle = JSON.parse(readFileSync(join(dist, "stube-bundle.json"), "utf8")) as {
    entry: string;
    css: string[];
    contract: string;
  };
  const at = (name: string) => "/ui/modules/calendar/" + name;
  const pad = (n: number) => String(n).padStart(2, "0");
  const items = EVENTS.map(([title, day, start, end, days = 1], n) => {
    const on = `2027-03-${pad(day)}`;
    const time = (clock?: string) => `${on}T${clock ?? ""}:00${day >= 28 ? "+02:00" : "+01:00"}`;
    const repeats = !/evening|Dentist|cake|parcel|lake|Club/.test(title);
    return {
      id: `stube:calendar:event:0190aa00-0000-7000-8000-0000000000${pad(n)}`,
      calendar: /Dentist|cake/.test(title) ? PRIVATE : /Chess|Club/.test(title) ? CLUB : HOUSEHOLD,
      etag: '"tag"',
      title,
      place: title === "Football practice" ? "Sports ground" : null,
      start: start ? time(start) : on,
      end: end ? time(end) : `2027-03-${pad(day + days)}`,
      all_day: !start,
      repeats,
      first: false,
      changed: false,
      recurrence_id: repeats ? on : null,
      too_often: false,
    };
  }).sort((a, b) => a.start.localeCompare(b.start));
  // One cancelled day, shown crossed out in the month and in the list of its day.
  const cancelledItem = {
    id: "stube:calendar:event:0190aa00-0000-7000-8000-000000000099",
    calendar: HOUSEHOLD,
    etag: '"tag"',
    title: "School trip",
    place: "Museum",
    start: "2027-03-18T09:00:00+01:00",
    end: "2027-03-18T15:00:00+01:00",
    all_day: false,
    repeats: false,
    first: false,
    changed: false,
    recurrence_id: null,
    too_often: false,
    cancelled: true,
  };
  // Two people with a birthday, for a picture of their own.
  const birthdays = [["Kim Example", null], ["Robin Example", 40]].map(([title, age], n) => ({
    id: `stube:contacts:card:0190aa00-0000-7000-8000-00000000004${String(n)}`,
    calendar: BIRTHDAYS,
    etag: '"tag"',
    title,
    place: null,
    start: "2027-03-17",
    end: "2027-03-18",
    all_day: true,
    repeats: true,
    first: false,
    changed: false,
    recurrence_id: "2027-03-17",
    too_often: false,
    birthday: { age },
  }));
  const training = (time: string) => ({ date_time: `2027-03-03T${time}:00`, time_zone: zone });
  const football = {
    etag: '"tag"',
    ical: "",
    has_reminder: true,
    event: {
      calendar: HOUSEHOLD,
      title: "Football practice",
      start: training("17:30"),
      end: training("19:00"),
      repeat: { frequency: "weekly", interval: 1, weekdays: ["mo", "we"], until: "2027-06-30" },
      reminders: [{ id: 0, minutes_before_start: 60 }],
      location: "Sports ground",
      notes: "Bring shin guards and a bottle of water",
    },
  };
  const later = (time: string) => ({ date_time: `2027-03-17T${time}:00`, time_zone: zone });
  const from17 = { ...football, event: { ...football.event, start: later("17:30"), end: later("19:00") } };
  const only17 = { ...from17, event: { ...from17.event, repeat: null } };
  for (const [scheme, width, height] of [
    ["light", 1180, 860],
    ["dark", 1180, 860],
    ["light", 360, 740],
    ["dark", 360, 740],
  ] as const) {
    const hostPage = renderHostPage({
      bridge: hostScript(),
      importMap: JSON.parse(readFileSync(join(SHELL_DIST, "importmap.json"), "utf8")).imports,
      config: {
        contractVersion: "1.3.0",
        module: { id: "calendar", version: "0.1.0" },
        bundle: { entry: at(bundle.entry), css: bundle.css.map(at), contract: bundle.contract },
        route: "/",
        theme: { scheme, contrast: "normal", reducedMotion: true },
      },
    }).html;
    let contacts = false;
    let cancelled = false;
    const backend = await startBackend({
      hostPage,
      api: ({ path }) => {
        for (const asset of [bundle.entry, ...bundle.css])
          if (path === at(asset))
            return { body: readFileSync(join(dist, asset)), type: asset.endsWith(".js") ? "text/javascript" : "text/css" };
        const query = new URL(path, "http://stube.test").searchParams;
        if (path.startsWith("/api/calendar/v1/occurrences"))
          return {
            body: {
              items: [...(contacts ? birthdays : []), ...items, ...(cancelled ? [cancelledItem] : [])].filter((item) => item.end > (query.get("from") ?? "") && item.start < (query.get("to") ?? "")),
              next_cursor: null,
              incomplete: false,
            },
          };
        if (path === "/api/calendar/v1/calendars?deleted=true")
          return {
            body: {
              items: [
                { id: CLUB.replace(/3$/, "4"), kind: "added", owner: "stube:core:account:0190c1c2-0000-7000-8000-000000000001", can_change: true, seen_by: "you", name: "Choir", colour: "purple", events: 38, restorable_until: "2027-04-12T09:00:00Z" },
                { id: CLUB.replace(/3$/, "5"), kind: "added", owner: "stube:core:account:0190c1c2-0000-7000-8000-000000000001", can_change: true, seen_by: "you", name: "House move", colour: "orange", events: 1, restorable_until: "2027-03-24T09:00:00Z" },
              ],
            },
          };
        if (path === "/api/calendar/v1/calendars")
          return {
            body: {
              items: [
                { id: HOUSEHOLD, kind: "shared", hidden: false, can_change: true, seen_by: "household", name: "Household", colour: "blue", events: 7 },
                { id: PRIVATE, kind: "private", hidden: false, can_change: true, seen_by: "you", name: "Private", colour: "teal", events: 2 },
                { id: CLUB, kind: "added", hidden: false, owner: "stube:core:account:0190c1c2-0000-7000-8000-000000000001", can_change: true, seen_by: "you", name: "Chess club", colour: "red", events: 3 },
                ...(contacts
                  ? [{ id: BIRTHDAYS, kind: "private", hidden: false, can_change: false, seen_by: "you", name: "Birthdays", colour: "pink", events: 2, birthdays: true }]
                  : []),
              ],
            },
          };
        if (path.startsWith("/api/calendar/v1/events/")) 
          return { body: query.has("and_following") ? from17 : query.has("recurrence_id") ? only17 : football };
        return undefined;
      },
    });
    const browser = await chromium.launch();
    try {
      const { page, errors } = await openFilesHost(browser, backend, { width, height, timezoneId: zone });
      await page.clock.setFixedTime("2027-03-17T10:00:00+01:00");
      await page.reload();
      const wide = width > 600;
      // The first time: a week in a wide window, a day in a narrow one, where the list below
      // names each event a second time.
      await page.getByRole("button", { name: /Football practice/ }).first().waitFor();
      await page.getByText("Week", { exact: true }).click();
      // A phone has no hours in a week, only the list of the chosen day.
      await page.getByRole("button", { name: wide ? /^Mika's birthday/ : /Football practice/ }).waitFor();
      const shoot = async (name: string) => {
        // Icons load after the page. One is there once its outline has a size.
        await page.waitForFunction(() => {
          const icons = (root: ParentNode): SVGGraphicsElement[] =>
            [...root.querySelectorAll("*")].flatMap((node) =>
              node.shadowRoot ? icons(node.shadowRoot) : node.matches("svg.icon use") ? [node as SVGGraphicsElement] : [],
            );
          return icons(document).every((icon) => !icon.parentElement?.checkVisibility() || icon.getBBox().width > 0);
        });
        await page.screenshot({
          path: `${shots}/${name}-${wide ? "wide" : "phone"}-${scheme}.png`,
          animations: "disabled",
        });
      };
      await shoot("week");
      await page.getByText("Day", { exact: true }).click();
      await page.getByRole("button", { name: /Football practice/ }).first().waitFor();
      await shoot("day");
      await page.getByText("Month", { exact: true }).click();
      await page.getByRole("button", { name: /March 17, 2027, today, 4 events/ }).waitFor();
      await shoot("month");
      const refresh = async () => {
        await page.getByRole("button", { name: "More actions" }).click();
        await page.getByRole("menuitem", { name: "Refresh" }).click();
      };
      cancelled = true;
      await refresh();
      await page.getByRole("button", { name: /March 18, 2027, 1 event/ }).click();
      await page.getByRole("button", { name: /School trip.*Cancelled/i }).first().waitFor();
      await shoot("cancelled");
      cancelled = false;
      await refresh();
      await page.getByRole("button", { name: /March 17, 2027, today, 4 events/ }).click();
      await page.getByRole("button", { name: /Football practice/ }).first().waitFor();
      contacts = true;
      await refresh();
      await page.getByRole("list").getByText("Birthday, turns 40").waitFor();
      await shoot("birthdays");
      if (!wide) {
        await page.getByRole("button", { name: "Calendars", exact: true }).click();
        await page.getByText("From Contacts").waitFor();
        await shoot("birthdays-list");
        await page.getByRole("button", { name: "Close" }).last().click();
      }
      await page.getByText("Week", { exact: true }).click();
      await page.getByRole("button", { name: /Robin Example/ }).waitFor();
      await shoot("birthdays-week");
      await page.getByText("Month", { exact: true }).click();
      contacts = false;
      await refresh();
      await page.getByRole("button", { name: /March 17, 2027, today, 4 events/ }).waitFor();
      // At the side of a wide window, and a panel in a narrow one.
      const list = async () => {
        if (!wide) await page.getByRole("button", { name: "Calendars", exact: true }).click();
      };
      await list();
      if (!wide) await shoot("calendars");
      await page.getByRole("button", { name: "More for Household" }).click();
      await page.getByRole("menuitem", { name: "Save as a file" }).waitFor();
      await shoot("actions");
      await page.keyboard.press("Escape");
      await page.getByRole("button", { name: "New calendar" }).click();
      await page.getByRole("textbox", { name: "Name" }).fill("Allotment");
      await page.getByText("Green", { exact: true }).click();
      await shoot("calendar");
      await page.getByRole("button", { name: "Cancel" }).click();
      await list();
      await page.getByRole("button", { name: "More for Chess club" }).click();
      await page.getByRole("menuitem", { name: "Delete calendar" }).click();
      await page.getByRole("dialog").waitFor();
      await shoot("delete");
      await page.getByRole("button", { name: "Cancel" }).click();
      await page.getByRole("button", { name: "More actions" }).click();
      await page.getByRole("menuitem", { name: "Deleted calendars" }).click();
      await page.getByRole("button", { name: "Restore Choir" }).waitFor();
      await shoot("deleted");
      await page.getByRole("button", { name: "Close" }).last().click();
      await page.getByRole("button", { name: "Football practice" }).click();
      await page.getByRole("article", { name: "Football practice" }).waitFor();
      await shoot("details");
      await page.getByRole("button", { name: "Edit" }).click();
      await page.getByRole("dialog").waitFor();
      await shoot("which");
      await page.getByRole("button", { name: "This and all following days" }).click();
      await page.getByRole("form").waitFor();
      await shoot("following");
      await page.getByRole("button", { name: "Delete this and all following days" }).click();
      await page.getByRole("dialog").waitFor();
      await shoot("delete-following");
      await page.getByRole("button", { name: "Cancel" }).last().click();
      await page.getByRole("button", { name: "Cancel" }).click();
      await page.getByRole("button", { name: "Edit" }).click();
      await page.getByRole("button", { name: "All days" }).click();
      await page.getByRole("form").waitFor();
      await page.setViewportSize({ width: Math.min(width, 640), height: 1240 });
      await shoot("event");
      await page.getByRole("button", { name: "Move to …" }).click();
      await page.getByRole("menuitem", { name: "Private" }).click();
      await page.getByRole("dialog").waitFor();
      await shoot("move");
      await page.getByRole("button", { name: "Cancel" }).last().click();
      await page.getByRole("button", { name: "Cancel" }).click();
      await page.getByRole("button", { name: "Close" }).click();
      await page.getByRole("button", { name: "New event" }).click();
      await page.getByRole("radio", { name: "Private" }).waitFor();
      await shoot("new");
      expect(errors).toEqual([]);
    } finally {
      await browser.close();
      await backend.close();
    }
  }
}, 120_000);
