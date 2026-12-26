import { describe, expect, it } from "vitest";
import {
  type BackupReport,
  close,
  noticeText,
  readNotice,
} from "../src/notice/backup.ts";

const NOW = Date.parse("2026-06-15T12:00:00Z");
const ago = (hours: number) => new Date(NOW - hours * 3_600_000).toISOString();

const report = (
  alert: BackupReport["alert"],
  last: string | null,
): BackupReport => ({ alert, backup: { last_success_at: last } });

const storage = () => {
  const values = new Map<string, string>();
  return {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => void values.set(key, value),
    removeItem: (key: string) => void values.delete(key),
  };
};

const api = (body: unknown, status = 200) => ({
  fetch: () => Promise.resolve(Response.json(body, { status })),
});

describe("backup notice", () => {
  it("says_what_happened_how_old_and_what_to_do", () => {
    expect(noticeText(report("stopped", ago(9 * 24)), NOW)).toBe(
      "Backups have stopped. The last good one is 9 days old. Check that the backup service is running.",
    );
    expect(noticeText(report("full", ago(1)), NOW)).toBe(
      "The backup destination is full. The last good one is 1 hour old. Free space there or choose another destination.",
    );
    expect(noticeText(report("failing", null), NOW)).toBe(
      "Backups are failing. There is no good backup yet. Check the backup service's log.",
    );
  });

  it("says_nothing_without_an_alert", () => {
    expect(noticeText(report(null, ago(1)), NOW)).toBeNull();
    expect(noticeText({ alert: null, backup: null }, NOW)).toBeNull();
  });

  it("stays_closed_for_a_day_and_then_returns", async () => {
    const kept = storage();
    const server = api(report("full", null));
    close(kept, "k", NOW);
    const day = 24 * 3_600_000;
    expect(await readNotice(server, kept, "k", NOW + day - 1)).toBeNull();
    expect(await readNotice(server, kept, "k", NOW + day)).toContain("full");
  });

  it("a_good_backup_ends_it_and_the_next_problem_is_told_at_once", async () => {
    const kept = storage();
    close(kept, "k", NOW);
    expect(
      await readNotice(api(report(null, ago(0))), kept, "k", NOW),
    ).toBeNull();
    expect(
      await readNotice(api(report("full", ago(0))), kept, "k", NOW),
    ).toContain("full");
  });

  it("clears_for_a_refused_reader_and_keeps_through_a_failed_request", async () => {
    expect(await readNotice(api({}, 403), storage(), "k", NOW)).toBeNull();
    expect(await readNotice(api({}, 503), storage(), "k", NOW)).toBeUndefined();
  });
});
