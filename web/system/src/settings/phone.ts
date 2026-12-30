import type { Discovery } from "../api.ts";
import { texts } from "../texts/index.ts";

/** An app a phone can sync, and what the account it needs is called there. */
export interface PhoneApp {
  readonly id: string;
  readonly account: "CalDAV" | "CardDAV";
  /** Its tasks go to the app for reminders. Everything else goes to the app of the same name. */
  readonly reminders: boolean;
}

const ACCOUNTS = [
  ["caldav", "CalDAV"],
  ["carddav", "CardDAV"],
] as const;

/**
 * The kind of phone account behind `protocols`, if a phone can sync them. Discovery leaves open
 * how a later server names a protocol, so anything but a known name counts for nothing.
 */
export const phoneAccount = (
  protocols: readonly unknown[],
): PhoneApp["account"] | undefined =>
  ACCOUNTS.find(([protocol]) => protocols.includes(protocol))?.[1];

/** The app `id` as a phone sees it; null when the server offers no phone account for it. */
export function phoneApp(
  discovery: Partial<Discovery>,
  id: string | null,
): PhoneApp | null {
  const module = discovery.modules?.find((m) => m.id === id);
  const account = phoneAccount(module?.protocols ?? []);
  return module && account
    ? { id: module.id, account, reminders: module.id === "tasks" }
    : null;
}

/** Where a client of `app` signs in. The CalDAV and CardDAV routes end in a slash. */
export function serverUrl(discovery: Partial<Discovery>, app: string): string {
  const base = (discovery.public_url ?? location.origin).replace(/\/+$/, "");
  const slash = phoneApp(discovery, app) ? "/" : "";
  return `${base}/dav/${encodeURIComponent(app)}${slash}`;
}

const LOOPBACK = /^(localhost|.+\.localhost|127\..+|\[::1\]|0\.0\.0\.0)$/;

/** Why a phone cannot use the address `server`, if so. */
export function unusable(server: string): "onlyHere" | "notSecure" | null {
  const { protocol, hostname } = new URL(server);
  if (LOOPBACK.test(hostname)) return "onlyHere";
  return protocol === "https:" ? null : "notSecure";
}

/** Whether, and from where, a phone can use the address `server`. */
export const reach = (server: string): string =>
  texts().phone[unusable(server) ?? "reachable"];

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
