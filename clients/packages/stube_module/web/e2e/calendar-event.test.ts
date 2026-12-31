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
const id = (n: number) => `0190aa00-0000-7000-8000-00000000000${String(n)}`;
const own = "stube:calendar:calendar:" + id(1);

test.skipIf(!existsSync(manifest) || !existsSync(join(SHELL_DIST, "importmap.json")))(
  "a_found_event_opens_on_a_phone",
  async () => {
    const bundle = JSON.parse(readFileSync(manifest, "utf8")) as { entry: string; css: string[]; contract: string };
    const at = (name: string) => "/ui/modules/calendar/" + name;
    const imports = JSON.parse(readFileSync(join(SHELL_DIST, "importmap.json"), "utf8")) as { imports: Record<string, string> };
    const backend = await startBackend({
      hostPage: renderHostPage({
        bridge: hostScript(),
        importMap: imports.imports,
        config: {
          contractVersion: "1.3.0",
          module: { id: "calendar", version: "0.1.0" },
          bundle: { entry: at(bundle.entry), css: bundle.css.map(at), contract: bundle.contract },
          // The first result opens Calendar.
          route: `/event/${id(2)}?day=2027-03-23`,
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
        const url = new URL(path, "http://stube.test");
        if (url.pathname === "/api/calendar/v1/calendars")
          return { body: { items: [{ id: own, kind: "private", name: "Private", colour: "teal", events: 2 }] } };
        if (url.pathname !== "/api/calendar/v1/occurrences") return undefined;
        const items = [
          { n: 2, title: "Dentist", on: "2027-03-23" },
          { n: 3, title: "Choir", on: "2027-05-11" },
        ]
          .map(({ n, title, on }) => ({
            id: "stube:calendar:event:" + id(n),
            calendar: own,
            etag: '"tag"',
            title,
            place: null,
            start: `${on}T10:00:00+00:00`,
            end: `${on}T10:30:00+00:00`,
            all_day: false,
            repeats: false,
            first: false,
            changed: false,
            recurrence_id: null,
            too_often: false,
          }))
          .filter(({ start }) => start >= (url.searchParams.get("from") ?? "") && start < (url.searchParams.get("to") ?? ""));
        return { body: { items, next_cursor: null, incomplete: false } };
      },
    });
    const browser = await chromium.launch();
    try {
      const { page, errors } = await openFilesHost(browser, backend, { width: 390, height: 820, timezoneId: "Etc/UTC" });
      // Day has it in the hours and, on a phone, again in the list below them.
      const chosen = page.locator('[data-event][aria-current="true"]').first();
      // A phone that was not used for Calendar before starts with one day.
      await page.getByRole("heading", { name: /23 Mar|Mar 23/ }).first().waitFor();
      await chosen.waitFor();
      expect(await page.getByRole("radio", { name: "Day", exact: true }).isChecked()).toBe(true);
      expect(await chosen.getAttribute("aria-label")).toMatch(/^Dentist/);
      // The person does not have to scroll to it.
      await expect
        .poll(() =>
          chosen.evaluate((row) => {
            const { top, bottom } = row.getBoundingClientRect();
            return top >= 0 && bottom <= innerHeight;
          }),
        )
        .toBe(true);

      // The next result, while Calendar is open.
      const show = (path: string) =>
        page.evaluate((path) => {
          (window as unknown as { __stubeBridgePush: (type: string, payload: object) => void }).__stubeBridgePush("route", { path });
        }, path);
      await show(`/event/${id(3)}?day=2027-05-11`);
      await expect.poll(() => chosen.getAttribute("aria-label")).toMatch(/^Choir/);

      // In the month, the event is in the list of the day.
      await page.getByRole("radiogroup").getByText("Month", { exact: true }).click();
      await page.getByRole("heading", { name: "May 2027" }).first().waitFor();
      await show(`/event/${id(2)}?day=2027-03-23`);
      await page.getByRole("heading", { name: "Mar 2027" }).first().waitFor();
      await expect.poll(() => chosen.textContent().then((text) => text?.trim())).toMatch(/Dentist/);

      // Back.
      await show("/");
      await expect.poll(() => chosen.count()).toBe(0);
      await page.getByRole("grid").waitFor();
      expect(errors).toEqual([]);
    } finally {
      await browser.close();
      await backend.close();
    }
  },
);
