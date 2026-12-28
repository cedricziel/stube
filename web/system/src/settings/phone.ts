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

/** The kind of phone account behind `protocols`, if a phone can sync them. */
export const phoneAccount = (
  protocols: readonly string[],
): PhoneApp["account"] | undefined =>
  ACCOUNTS.find(([protocol]) => protocols.includes(protocol))?.[1];

/** The app `id` as a phone sees it; null when the server offers no phone account for it. */
export function phoneApp(
  discovery: Discovery,
  id: string | null,
): PhoneApp | null {
  const module = discovery.modules?.find((m) => m.id === id);
  const account = phoneAccount(module?.protocols ?? []);
  return module && account ? { id: module.id, account } : null;
}

/** Where a client of `app` signs in. The CalDAV and CardDAV routes end in a slash. */
export function serverUrl(discovery: Discovery, app: string): string {
  const base = (discovery.public_url ?? location.origin).replace(/\/+$/, "");
  const slash = phoneApp(discovery, app) ? "/" : "";
  return `${base}/dav/${encodeURIComponent(app)}${slash}`;
}

const LOOPBACK = /^(localhost|.+\.localhost|127\..+|\[::1\]|0\.0\.0\.0)$/;

/** Why a phone cannot use the address `server`, if so. */
export function unusable(server: string): string | null {
  const { protocol, hostname } = new URL(server);
  return LOOPBACK.test(hostname)
    ? "it only works on the server itself"
    : protocol !== "https:"
      ? "it does not start with https"
      : null;
}

/** Whether, and from where, a phone can use the address `server`. */
export function reach(server: string): string {
  const reason = unusable(server);
  return reason === null
    ? "The phone must be able to reach this address, also away from home."
    : `A phone cannot use this address, because ${reason}. The person who runs this server can change it.`;
}

export type Device = "iphone" | "mac" | "android";

/** The device this page runs on, or the likeliest phone when it is none of them. */
export function thisDevice(): Device {
  const { platform, maxTouchPoints, userAgent } = navigator;
  if (userAgent.includes("Android")) return "android";
  // An iPad calls itself a Mac, but only the iPad has a touch screen.
  return platform.startsWith("Mac") && maxTouchPoints < 2 ? "mac" : "iphone";
}

/** Whether this device can take the setup itself. */
export const canSetUp = (): boolean =>
  /^(Mac|iP)/.test(navigator.platform) || thisDevice() === "android";

/** What to call this device until its owner says otherwise. */
export function deviceName(): string {
  const device = thisDevice();
  if (device === "android") return "Android";
  if (device === "mac") return "Mac";
  return navigator.platform.startsWith("iPhone") ? "iPhone" : "iPad";
}
