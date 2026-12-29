/**
 * What the shell says about backups unasked. The server decides whether there is something
 * to tell (`alert`); this only words it and remembers that the person closed it.
 */
import { ProblemError, type ApiAccess } from "@stube/sdk";
import { createApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";
import { texts } from "../texts/index.ts";

type Schemas = components["schemas"];

/** What the notice reads of the server's report. */
export interface BackupReport extends Pick<Schemas["BackupReport"], "alert"> {
  readonly backup?: Pick<Schemas["BackupStatus"], "last_success_at"> | null;
}

export type NoticeStorage = Pick<Storage, "getItem" | "setItem" | "removeItem">;

const HOUR = 3_600_000;
/** How long a closed notice stays away while the problem lasts. */
const CLOSED_FOR = 24 * HOUR;

export type Alert = NonNullable<BackupReport["alert"]>;
const ALERTS: readonly Alert[] = ["full", "failing", "stopped"];

/** The time since the last good backup: in days, or in hours below two days. */
function age(milliseconds: number): string {
  const hours = Math.max(1, Math.floor(milliseconds / HOUR));
  return hours < 48
    ? texts().backup.lastGood(hours, "hour")
    : texts().backup.lastGood(Math.floor(hours / 24), "day");
}

export function noticeText(report: BackupReport, now: number): string | null {
  if (!report.alert) return null;
  const t = texts().backup;
  const last = report.backup?.last_success_at;
  return [
    t[report.alert],
    last ? age(now - Date.parse(last)) : t.never,
    t[`${report.alert}Advice`],
  ].join(" ");
}

export interface Notice {
  readonly alert: Alert;
  readonly text: string;
}

export interface BackupNotices {
  /**
   * What to show at `now`, or null for nothing. Undefined when the server did not answer, so
   * what is shown stays.
   */
  read(now: number): Promise<Notice | null | undefined>;
  /** Hides `alert`, and no other one, for a day. */
  close(alert: Alert, now: number): void;
}

/** The notices of one account, whose closings are kept under `key`. */
export function backupNotices(
  api: Pick<ApiAccess, "fetch">,
  storage: NoticeStorage,
  key: string,
): BackupNotices {
  const closedKey = (alert: string) => `${key}.${alert}`;
  const client = createApiClient<paths>(api);
  // A household manager who does not administer the instance: asked once, not for ever.
  let refused = false;

  const closed = (alert: Alert, now: number): boolean => {
    try {
      const at = Number(storage.getItem(closedKey(alert)) ?? Number.NaN);
      return now - at < CLOSED_FOR;
    } catch {
      return false;
    }
  };
  const forget = (): void => {
    try {
      for (const alert of ALERTS) storage.removeItem(closedKey(alert));
    } catch {
      // Nothing was stored then either.
    }
  };

  return {
    async read(now) {
      if (refused) return null;
      let report: BackupReport;
      try {
        ({ data: report } = await client.GET("/api/v1/system/backup"));
      } catch (error) {
        if (!(error instanceof ProblemError)) throw error;
        refused = error.status === 403;
        return refused ? null : undefined;
      }
      const text = noticeText(report, now);
      if (!report.alert || text === null) {
        // The next problem is told at once, however recently one was closed.
        forget();
        return null;
      }
      return closed(report.alert, now) ? null : { alert: report.alert, text };
    },
    close(alert, now) {
      try {
        storage.setItem(closedKey(alert), String(now));
      } catch {
        // Without storage the notice returns with the next check.
      }
    },
  };
}
