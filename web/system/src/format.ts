import type { SessionInfo } from "@stube/sdk";

/** A timestamp as a medium date and short time in the person's locale and time zone. */
export function dateTime(session: SessionInfo, iso: string): string {
  return new Intl.DateTimeFormat(session.locale, {
    dateStyle: "medium",
    timeStyle: "short",
    timeZone: session.timeZone,
  }).format(new Date(iso));
}

/** Bytes in a gigabyte, in the decimal units `bytes` shows. */
export const GB = 1e9;

const BYTE_UNITS = [
  "byte",
  "kilobyte",
  "megabyte",
  "gigabyte",
  "terabyte",
  "petabyte",
] as const;

/** A byte count in decimal units (1 GB = 10⁹ bytes), such as "3.5 GB". */
export function bytes(session: SessionInfo, count: number): string {
  let unit = 0;
  let value = count;
  // Compare the shown value, so 999.96 MB moves up to "1 GB" instead of showing "1,000 MB".
  while (Math.round(value * 10) / 10 >= 1000 && unit < BYTE_UNITS.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return new Intl.NumberFormat(session.locale, {
    style: "unit",
    unit: BYTE_UNITS[unit],
    unitDisplay: unit === 0 ? "long" : "short",
    maximumFractionDigits: 1,
  }).format(value);
}

/** A module's name from its id until discovery carries display names: `music` → "Music". */
export const appName = (id: string): string =>
  id.charAt(0).toUpperCase() + id.slice(1);

/** The apps a list of `app:verb` scopes reaches, once each: `files:read files:write` → `files`. */
export const scopeApps = (scopes: readonly string[]): string[] => [
  ...new Set(scopes.map((s) => s.split(":")[0] ?? s)),
];

/** How long before `now` a timestamp was, such as "3 hours ago". */
export function age(
  session: SessionInfo,
  iso: string,
  now = Date.now(),
): string {
  const minutes = Math.max(1, Math.floor((now - Date.parse(iso)) / 60_000));
  const format = new Intl.RelativeTimeFormat(session.locale);
  if (minutes < 60) return format.format(-minutes, "minute");
  if (minutes < 48 * 60)
    return format.format(-Math.floor(minutes / 60), "hour");
  return format.format(-Math.floor(minutes / (24 * 60)), "day");
}
