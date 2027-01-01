import { beforeAll, expect, it } from "vitest";
import { fireEvent, screen } from "@testing-library/svelte";
import { json, open, problem } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

beforeAll(polyfillDialog);

const report = {
  device_id: "0190aa00-0000-7000-8000-0000000000a1",
  observed_ms: Date.now(),
  last_completed_ms: Date.now() - 86_400_000,
  completed: false,
  done: 12,
  failed: 1,
  queued: 2,
  skipped: 3,
  unread_shared: 4,
};

async function show(answer: () => Response) {
  open("/", {
    other: (url) =>
      url.pathname === "/api/photos/v1/phone-backups" ? answer() : undefined,
  });
  // The line is fetched beside the timeline, which takes a while on a loaded machine.
  await fireEvent.click(
    await screen.findByRole(
      "button",
      { name: /Phone backups|phones? / },
      { timeout: 5000 },
    ),
  );
}

it("stale_phone_shows_recovery", async () => {
  await show(() => json({ reports: [report] }));
  expect(await screen.findByText(/No completed scan in 24 hours/)).toBeTruthy();
  expect(screen.getByText(/Scan interrupted/)).toBeTruthy();
  expect(screen.getByText(/1 failed/).textContent).toContain("3 skipped");
  expect(screen.getByText(/open Backup on that phone/i)).toBeTruthy();
});

it("phone_reports_clear_on_denial", async () => {
  let denied = false;
  await show(() =>
    denied
      ? problem("Access revoked", 403, "urn:stube:problem:forbidden")
      : json({ reports: [report] }),
  );
  await screen.findByText(/1 failed/);
  denied = true;
  await fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
  await screen.findByText(/Access revoked/);
  expect(screen.queryByText(/1 failed/)).toBeNull();
});

it("does not claim success before a phone reports", async () => {
  await show(() => json({ reports: [] }));
  expect(await screen.findByText("No phone reports yet")).toBeTruthy();
});
