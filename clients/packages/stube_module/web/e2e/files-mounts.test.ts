import { chromium, type Browser, type Page } from "playwright";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { type Api, type Backend, startBackend } from "./backend.ts";
import { filesHostPage, openFilesHost } from "./files-host.ts";

const PHONE = { width: 360, height: 740, hasTouch: true };
const uuid = (n: number): string => `0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`;
const folder = (n: number, name: string, origin = "managed") => ({
  id: `stube:files:folder:${uuid(n)}`,
  kind: "folder",
  name,
  version: 1,
  origin,
  available: true,
  modified_at: "2026-12-01T10:00:00Z",
});
const HOME = folder(1, "");
const FAMILY = folder(2, "");
const MEDIA = folder(3, "Holiday films and photos from the old computer", "external");
const FILM = { ...folder(4, "Harbour.mp4", "external"), id: `stube:files:file:${uuid(4)}`, kind: "file", size: 9_000_000, media_type: "video/mp4" };

/** What the server holds: `media` is attached or offered. */
let attached = false;
const api: Api = ({ path, method }) => {
  const { pathname } = new URL(path, "http://stube.test");
  if (pathname === "/api/files/v1/spaces")
    return {
      body: {
        items: [
          { id: "sp_home", kind: "home", name: null, root: HOME.id, state: "s1" },
          { id: "sp_family", kind: "shared", name: "Family", root: FAMILY.id, state: "s1" },
        ],
      },
    };
  const [, id, rest] = /^\/api\/files\/v1\/(?:nodes|folders)\/([^/]+)(?:\/(.+))?$/.exec(pathname) ?? [];
  const node = [HOME, FAMILY, MEDIA].find((each) => id && each.id.endsWith(id));
  if (node && !rest) return { body: node };
  if (node && rest === "path") return { body: { items: node === MEDIA ? [FAMILY] : [] } };
  if (node && rest === "children")
    return { body: { items: node === MEDIA ? [FILM] : [], next_cursor: null, state: "s1" } };
  if (pathname === "/api/files/v1/mounts/available")
    return { body: { items: [{ config_id: "media", label: "media", attached }] } };
  if (pathname.startsWith("/api/files/v1/mounts") && method !== "GET") {
    attached = method === "POST";
    return { status: attached ? 201 : 202, body: {} };
  }
  if (pathname === "/api/files/v1/mounts")
    return {
      body: {
        items: attached
          ? [
              {
                id: `stube:files:mount:${uuid(9)}`,
                config_id: "media",
                folder: MEDIA.id,
                state: "ready",
                held_removals: null,
                root_changed: false,
                last_scan_at: "2026-12-02T10:00:00Z",
                problem: null,
                entries: 1204,
                last_scan: null,
                background_reading: true,
              },
            ]
          : [],
      },
    };
  if (pathname === "/api/v1/authz/check") return { body: { allowed: true } };
  return pathname.startsWith("/api/") ? { body: { items: [], next_cursor: null, state: "s1" } } : undefined;
};

let browser: Browser;
let backend: Backend;
let page: Page;

beforeAll(async () => {
  backend = await startBackend({ hostPage: filesHostPage({ route: "/mounts" }), api });
  browser = await chromium.launch();
});
afterEach(async () => {
  await page?.close();
});
afterAll(async () => {
  await browser?.close();
  await backend?.close();
});

/** Nothing on the page is wider than the phone. */
const fits = async (): Promise<void> => {
  const outside = await page.evaluate(() => {
    const seen: string[] = [];
    const look = (root: Document | ShadowRoot): void => {
      for (const el of root.querySelectorAll<HTMLElement>("*")) {
        if (el.shadowRoot) look(el.shadowRoot);
        if (el.matches("button, p, h2, li, input, dialog") && el.checkVisibility() && el.getBoundingClientRect().right > innerWidth)
          seen.push(`${el.tagName} ${el.textContent?.trim().slice(0, 40) ?? ""}`);
      }
    };
    look(document);
    return seen;
  });
  expect(outside).toEqual([]);
};

describe("Mounted folders in the real Files bundle in the host page", () => {
  it("files_mount_is_attached_opened_and_detached_on_a_phone", async () => {
    const host = await openFilesHost(browser, backend, PHONE);
    page = host.page;

    await page.getByRole("button", { name: "Attach: Media" }).tap();
    const attach = page.getByRole("dialog", { name: "Attach Media" });
    await attach.getByRole("button", { name: "Family" }).tap();
    await attach.getByText("Everyone who can open Family sees these files.").waitFor();
    await fits();
    await attach.getByRole("button", { name: "Attach", exact: true }).tap();

    await page.getByText("1,204 items").waitFor();
    await fits();
    await page.getByRole("button", { name: MEDIA.name, exact: true }).tap();
    await page.getByText(FILM.name).waitFor();

    await page.getByRole("button", { name: "More", exact: true }).tap();
    await page.getByRole("menuitem", { name: "Mounts" }).tap();
    await page.getByRole("button", { name: `Detach: ${MEDIA.name}` }).tap();
    const detach = page.getByRole("dialog");
    await detach.getByText("The files on the disk stay as they are.").waitFor();
    await fits();
    await detach.getByRole("button", { name: "Detach", exact: true }).tap();
    await page.getByRole("button", { name: "Attach: Media" }).waitFor();

    expect(host.errors).toEqual([]);
  });
});
