import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, within } from "@testing-library/svelte";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import { json, open } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

beforeAll(polyfillDialog);

const report = (extra: Record<string, unknown> = {}) => ({
  device_id: "0190aa00-0000-7000-8000-0000000000a1",
  observed_ms: Date.now(),
  last_completed_ms: Date.now(),
  completed: true,
  done: 12,
  failed: 0,
  queued: 0,
  skipped: 0,
  unread_shared: 0,
  ...extra,
});

const show = (texts: typeof de, reports: unknown[]) =>
  open("/", {
    texts,
    other: (url) => (url.pathname === "/api/photos/v1/phone-backups" ? json({ reports }) : undefined),
  });

const line = (name: RegExp) => screen.findByRole("button", { name }, { timeout: 5000 });

describe("Phone backups in German", () => {
  it("says_how_the_phones_are_and_what_each_one_reported", async () => {
    show(de, [report(), report({ device_id: "0190aa00-0000-7000-8000-0000000000b2", failed: 1, queued: 2 })]);

    await fireEvent.click(await line(/1 von 2 Handys braucht einen Blick/));

    const dialog = within(await screen.findByRole("dialog", { name: "Handy-Sicherungen" }));
    expect(await dialog.findByRole("heading", { name: /^Handy 0000b2 · / })).toBeTruthy();
    expect(dialog.getByText(/12 gesichert · 1 fehlgeschlagen · 2 warten/)).toBeTruthy();
    expect(dialog.getByRole("button", { name: "Aktualisieren" })).toBeTruthy();
    expect(dialog.getByRole("button", { name: "Schließen" })).toBeTruthy();
  });

  it("says_what_to_do_before_a_phone_reports", async () => {
    show(deFormal, []);

    await fireEvent.click(await line(/Handy-Sicherungen/));

    expect(await screen.findByText("Noch keine Meldung von einem Handy")).toBeTruthy();
    expect(screen.getByText(/Öffnen Sie auf Ihrem Handy/)).toBeTruthy();
  });

  it("says_that_all_are_up_to_date", async () => {
    show(de, [report()]);

    expect(await line(/1 Handy ist auf dem neuesten Stand/)).toBeTruthy();
  });
});
