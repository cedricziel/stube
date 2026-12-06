import type { SessionInfo } from "@stube/sdk";

/** A timestamp as a medium date and short time in the person's locale and time zone. */
export function dateTime(session: SessionInfo, iso: string): string {
  return new Intl.DateTimeFormat(session.locale, {
    dateStyle: "medium",
    timeStyle: "short",
    timeZone: session.timeZone,
  }).format(new Date(iso));
}
