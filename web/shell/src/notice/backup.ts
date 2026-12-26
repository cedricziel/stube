/**
 * What the shell says about backups unasked. The server decides whether there is something
 * to tell (`alert`); this only words it and remembers that the person closed it.
 */
import type { ApiAccess } from "@stube/sdk";

export interface BackupReport {
  readonly backup: { readonly last_success_at: string | null } | null;
  readonly alert: "full" | "failing" | "stopped" | null;
}

export type NoticeStorage = Pick<Storage, "getItem" | "setItem" | "removeItem">;

const HOUR = 3_600_000;
/** How long a closed notice stays away while the problem lasts. */
const CLOSED_FOR = 24 * HOUR;

const WORDS = {
  full: {
    what: "The backup destination is full.",
    todo: "Free space there or choose another destination.",
  },
  failing: {
    what: "Backups are failing.",
    todo: "Check the backup service's log.",
  },
  stopped: {
    what: "Backups have stopped.",
    todo: "Check that the backup service is running.",
  },
};

/** "9 days", or the hours below two days. */
function span(milliseconds: number): string {
  const hours = Math.max(1, Math.floor(milliseconds / HOUR));
  const [value, unit] =
    hours < 48 ? [hours, "hour"] : [Math.floor(hours / 24), "day"];
  return new Intl.NumberFormat("en", {
    style: "unit",
    unit,
    unitDisplay: "long",
  }).format(value);
}

export function noticeText(report: BackupReport, now: number): string | null {
  if (!report.alert) return null;
  const { what, todo } = WORDS[report.alert];
  const last = report.backup?.last_success_at;
  const age = last
    ? `The last good one is ${span(now - Date.parse(last))} old.`
    : "There is no good backup yet.";
  return `${what} ${age} ${todo}`;
}

export function close(storage: NoticeStorage, key: string, now: number): void {
  try {
    storage.setItem(key, String(now));
  } catch {
    // Without storage the notice returns with the next check.
  }
}

function closed(storage: NoticeStorage, key: string, now: number): boolean {
  try {
    const at = Number(storage.getItem(key) ?? Number.NaN);
    return now - at < CLOSED_FOR;
  } catch {
    return false;
  }
}

function forget(storage: NoticeStorage, key: string): void {
  try {
    storage.removeItem(key);
  } catch {
    // Nothing was stored then either.
  }
}

/**
 * The text to show now, or null for none. Undefined when the server did not answer, so what
 * is shown stays.
 */
export async function readNotice(
  api: Pick<ApiAccess, "fetch">,
  storage: NoticeStorage,
  key: string,
  now: number,
): Promise<string | null | undefined> {
  const response = await api.fetch("/api/v1/system/backup", {
    headers: { accept: "application/json" },
  });
  // A household manager who does not administer the instance.
  if (response.status === 403) return null;
  if (!response.ok) return undefined;
  const report = (await response.json()) as BackupReport;
  const text = noticeText(report, now);
  // The next problem is told at once, however recently the last one was closed.
  if (text === null) forget(storage, key);
  return text !== null && closed(storage, key, now) ? null : text;
}
