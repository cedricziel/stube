import type { AlbumTotals } from "./albums.ts";
import type { TimelineAsset } from "./timeline.ts";

const key = (account: string): string => `stube.photos.album-days.${account}`;

/** Whether this person last chose to see albums day by day, on this device. */
export function prefersDays(account: string | null): boolean {
  try {
    return account !== null && localStorage.getItem(key(account)) === "days";
  } catch {
    return false;
  }
}

/** Keeps the choice; a browser that stores nothing keeps it for as long as the album is open. */
export function keepDays(account: string | null, days: boolean): void {
  if (account === null) return;
  try {
    if (days) localStorage.setItem(key(account), "days");
    else localStorage.removeItem(key(account));
  } catch {
    // The choice still holds on the page.
  }
}

/** Whether an album can be shown day by day: it follows the calendar, for more than one day. */
export function hasDays(
  sort: string,
  items: readonly Pick<TimelineAsset, "taken_local">[],
  totals: AlbumTotals | null,
): boolean {
  if (!sort.startsWith("taken_")) return false;
  const { first_taken: first, last_taken: last } = totals ?? {};
  if (first && last) return first.slice(0, 10) !== last.slice(0, 10);
  const day = items[0]?.taken_local.slice(0, 10) ?? "";
  return items.some((item) => !item.taken_local.startsWith(day));
}
