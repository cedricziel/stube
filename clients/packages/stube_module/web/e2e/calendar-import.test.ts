import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright";
import { expect, test } from "vitest";
import { SHELL_DIST, startBackend } from "./backend.ts";
import { openFilesHost } from "./files-host.ts";
import { hostScript, renderHostPage } from "./render-host-page.ts";

// CALENDAR_SHOTS=<dir> also saves the pictures of docs/calendar-import.md.
const shots = process.env["CALENDAR_SHOTS"];
const root = new URL("../../../../../", import.meta.url).pathname;
const dist = join(root, "server/crates/stube-calendar/web/dist");
const manifest = join(dist, "stube-bundle.json");
const id = (n: number) => `0190aa00-0000-7000-8000-00000000000${String(n)}`;
const calendars = [
  { id: "stube:calendar:calendar:" + id(1), kind: "shared", can_change: true, seen_by: "household", name: "Household", colour: "blue", events: 7 },
  { id: "stube:calendar:calendar:" + id(2), kind: "private", can_change: true, seen_by: "you", name: "Private", colour: "teal", events: 2 },
];

/** A synthetic export. The server's own tests read such a file. */
const EXPORT = [
  "BEGIN:VCALENDAR",
  "VERSION:2.0",
  "PRODID:-//Example//Calendar//EN",
  ...Array.from({ length: 5_000 }, (_, n) =>
    [
      "BEGIN:VEVENT",
      `UID:${String(n)}@example.invalid`,
      `SUMMARY:Choir practice ${String(n)} in the community hall – bring notes`,
      "DTSTART:20270317T183000Z",
      "DTEND:20270317T200000Z",
      "END:VEVENT",
    ].join("\r\n"),
  ),
  "END:VCALENDAR",
  "",
].join("\r\n");

const left = [
  {
    reason: "task",
    count: 3,
    parts: [
      { line: 812, title: "Book the summer camp" },
      { line: 826, title: "Return library books" },
      { line: 1_204, title: "Renew passports" },
    ],
  },
  { reason: "unreadable", count: 1, parts: [{ line: 2_310, title: "Old reminder" }] },
];

test.skipIf(!existsSync(manifest) || !existsSync(join(SHELL_DIST, "importmap.json")))(
  "imports a calendar file inside Hub",
  async () => {
    const bundle = JSON.parse(readFileSync(manifest, "utf8")) as { entry: string; css: string[]; contract: string };
    const at = (name: string) => "/ui/modules/calendar/" + name;
    const schemes = shots ? (["light", "dark"] as const) : (["light"] as const);
    for (const scheme of schemes) {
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
      let lose = true;
      const backend = await startBackend({
        hostPage,
        api: ({ path, method }) => {
          for (const asset of [bundle.entry, ...bundle.css])
            if (path === at(asset))
              return {
                body: readFileSync(join(dist, asset)),
                type: asset.endsWith(".js") ? "text/javascript" : "text/css",
              };
          const { pathname, searchParams } = new URL(path, "http://stube.test");
          if (pathname === "/api/calendar/v1/calendars") return { body: { items: calendars } };
          if (pathname === "/api/calendar/v1/occurrences")
            return { body: { items: [], next_cursor: null, incomplete: false } };
          if (method !== "POST" || !pathname.endsWith("/import")) return undefined;
          const preview = searchParams.has("dry_run");
          if (!preview && lose) {
            lose = false;
            return { status: 503, body: { title: "Unavailable" }, type: "application/problem+json" };
          }
          return {
            body: {
              calendar: calendars[1]?.id,
              dry_run: preview,
              new: 4_988,
              same: 10,
              different: 2,
              replaced: 0,
              private: 0,
              left_out: left,
            },
          };
        },
      });
      const browser = await chromium.launch();
      try {
        const { page, errors } = await openFilesHost(browser, backend, { width: 360, height: 740 });
        const shoot = async (name: string) => {
          if (!shots) return;
          await page.setViewportSize({ width: 480, height: 740 });
          const box = await page.locator("[data-import-page]").boundingBox();
          await page.setViewportSize({ width: 480, height: Math.ceil((box?.height ?? 700) + 32) });
          await page.screenshot({ path: `${shots}/${name}-${scheme}.png`, animations: "disabled" });
          await page.setViewportSize({ width: 360, height: 740 });
        };
        await page.getByRole("button", { name: "More actions" }).click();
        await page.getByRole("menuitem", { name: "Import" }).click();
        await page
          .getByLabel("Calendar file")
          .setInputFiles({ name: "family.ics", mimeType: "", buffer: Buffer.from(EXPORT) });
        await page.getByText("4,988 new events").waitFor();
        await page.getByText("3 tasks").click();
        await page.getByText("Return library books").waitFor();
        await shoot("import");
        const section = page.locator("section").first();
        expect(await section.evaluate((el) => el.scrollWidth - el.clientWidth)).toBe(0);
        await page.getByRole("button", { name: "Import 4,988 events" }).click();
        await page.getByText(/already there are not added twice/).waitFor();
        await page.getByRole("button", { name: "Try again" }).click();
        await page.getByText("4,988 events added to Private").waitFor();
        await shoot("imported");
        const sent = backend.requests.filter(({ path }) => path.includes("/import"));
        expect(sent.map(({ path }) => path.split("?")[1])).toEqual(["dry_run=true", "", ""]);
        // Hub sends every byte of the file, each time.
        for (const { body, headers, path } of sent) {
          expect(path).toContain(id(2));
          expect(headers["content-type"]).toBe("text/calendar");
          expect(body === EXPORT).toBe(true);
        }
        // Android's Back: Hub tells the module that the route before is current.
        await page.evaluate(() => {
          (
            window as unknown as { __stubeBridgePush: (type: string, payload: object) => void }
          ).__stubeBridgePush("route", { path: "/" });
        });
        await page.getByRole("region", { name: "Hours" }).waitFor();
        expect(errors.filter((error) => !error.includes("503"))).toEqual([]);
      } finally {
        await browser.close();
        await backend.close();
      }
    }
  },
);
