import type { Discovery } from "../api.ts";

/** An app a phone can sync, and what the account it needs is called there. */
export interface PhoneApp {
  readonly id: string;
  readonly account: "CalDAV" | "CardDAV";
}

const ACCOUNTS = [
  ["caldav", "CalDAV"],
  ["carddav", "CardDAV"],
] as const;

/** The app `id` as a phone sees it; null when the server offers no phone account for it. */
export function phoneApp(
  discovery: Discovery,
  id: string | null,
): PhoneApp | null {
  const module = discovery.modules?.find((m) => m.id === id);
  const found = ACCOUNTS.find(([protocol]) =>
    module?.protocols.includes(protocol),
  );
  return module && found ? { id: module.id, account: found[1] } : null;
}

/** Where a client of `app` signs in. The CalDAV and CardDAV routes end in a slash. */
export function serverUrl(discovery: Discovery, app: string): string {
  const base = (discovery.public_url ?? location.origin).replace(/\/+$/, "");
  const slash = phoneApp(discovery, app) ? "/" : "";
  return `${base}/dav/${encodeURIComponent(app)}${slash}`;
}
