import { describe, expect, it, vi } from "vitest";
import {
  type BackupReport,
  backupNotices,
  noticeText,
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

/** Answers with each of `replies` in turn, then with the last one. */
const api = (...replies: [unknown, number?][]) => {
  let asked = 0;
  return {
    fetch: vi.fn(() => {
      const [body, status = 200] = replies[
        Math.min(asked++, replies.length - 1)
      ] ?? [null];
      return Promise.resolve(Response.json(body, { status }));
    }),
  };
};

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

  const day = 24 * 3_600_000;
  const told = async (
    alert: BackupReport["alert"],
    kept: ReturnType<typeof storage>,
    now = NOW,
  ) =>
    (await backupNotices(api([report(alert, ago(1))]), kept, "k").read(now))
      ?.text ?? null;
  const closed = (
    alert: "full" | "failing" | "stopped",
    kept: ReturnType<typeof storage>,
  ) => {
    backupNotices(api([null]), kept, "k").close(alert, NOW);
  };

  it("stays_closed_for_a_day_and_then_returns", async () => {
    const kept = storage();
    closed("full", kept);
    expect(await told("full", kept, NOW + day - 1)).toBeNull();
    expect(await told("full", kept, NOW + day)).toContain("full");
  });

  it("closing_one_alert_hides_no_other", async () => {
    const kept = storage();
    closed("failing", kept);
    expect(await told("full", kept)).toContain("full");
    closed("full", kept);
    expect(await told("full", kept)).toBeNull();
    expect(await told("failing", kept)).toBeNull();
    expect(await told("stopped", kept)).toContain("stopped");
  });

  it("a_good_backup_ends_it_and_the_next_problem_is_told_at_once", async () => {
    const kept = storage();
    closed("full", kept);
    expect(await told(null, kept)).toBeNull();
    expect(await told("full", kept)).toContain("full");
  });

  it("keeps_what_is_shown_through_a_failed_request", async () => {
    const notices = backupNotices(api([{}, 503]), storage(), "k");
    expect(await notices.read(NOW)).toBeUndefined();
  });

  it("asks_no_more_once_refused", async () => {
    const server = api([{}, 403], [report("full", null)]);
    const notices = backupNotices(server, storage(), "k");
    expect(await notices.read(NOW)).toBeNull();
    expect(await notices.read(NOW + day)).toBeNull();
    expect(server.fetch).toHaveBeenCalledOnce();
  });
});
