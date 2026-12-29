import { existsSync } from "node:fs";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { type Api, type Backend, FILES_DIST, SHELL_DIST, startBackend } from "./backend.ts";
import { filesHostPage, openFilesHost, toolbar } from "./files-host.ts";

const COMPACT = { width: 390, height: 844, hasTouch: true };
const HOME = "stube:files:folder:0190aa00-0000-7000-8000-000000000001";
const SAVE = "/api/v1/settings/files/household";

const SCAN = {
  id: "stube:files:file:0190aa00-0000-7000-8000-000000000002",
  kind: "file",
  name: "Brief.pdf",
  size: 2048,
  media_type: "application/pdf",
  modified_at: "2026-12-01T10:00:00Z",
  modified_by: null,
  version: 1,
  origin: "managed",
  blake3: null,
  available: true,
  scan_text: "partial",
};

let on = true;
const api: Api = ({ path, method }) => {
  const { pathname } = new URL(path, "http://stube.test");
  if (pathname === "/api/files/v1/spaces")
    return { body: { items: [{ id: "sp_home", kind: "home", name: null, root: HOME, state: "s1" }] } };
  if (/^\/api\/files\/v1\/nodes\/[^/]+$/.test(pathname))
    return { body: { id: HOME, kind: "folder", name: "Home", version: 1, origin: "managed", available: true } };
  if (pathname === "/api/v1/settings/files") return { body: { household: { read_scans: on }, account: {} } };
  if (pathname === SAVE && method === "PATCH") {
    on = !on;
    return { body: {} };
  }
  if (/^\/api\/files\/v1\/folders\/[^/]+\/children$/.test(pathname))
    return { body: { items: [SCAN], next_cursor: null, state: "s1" } };
  if (pathname === "/api/v1/activity") return { body: { orderedItems: [] } };
  return pathname.startsWith("/api/") ? { body: { items: [], next_cursor: null, state: "s1" } } : undefined;
};

let browser: Browser;
let backend: Backend;
let page: Page;

beforeAll(async () => {
  if (!existsSync(join(SHELL_DIST, "importmap.json")) || !existsSync(join(FILES_DIST, "stube-bundle.json")))
    throw new Error("The shell and the Files bundle are not built: run `make web` first");
  backend = await startBackend({ hostPage: filesHostPage(), api: (request) => api(request) });
  browser = await chromium.launch();
});

afterEach(async () => {
  await page?.close();
});

afterAll(async () => {
  await browser?.close();
  await backend?.close();
});

describe("Read scans in the real Files bundle in the host page", () => {
  it("files_read_scans_switch_works_on_a_phone", async () => {
    const host = await openFilesHost(browser, backend, COMPACT);
    page = host.page;

    await page.getByRole("button", { name: "More", exact: true }).waitFor();
    await toolbar(page, "Read scans");
    const dialog = page.getByRole("dialog", { name: "Read scans" });
    const toggle = dialog.getByRole("switch", { name: "Read scans" });
    await dialog.getByText("Turning this off erases the words already read").waitFor();
    const box = (await toggle.boundingBox())!;
    expect(box.x >= 0 && box.x + box.width <= COMPACT.width).toBe(true);
    await toggle.tap();
    await dialog.getByText("Reading is off.").waitFor();

    expect(await toggle.getAttribute("aria-checked")).toBe("false");
    expect(backend.requests.filter((r) => r.method === "PATCH" && r.path === SAVE)).toHaveLength(1);
    expect(host.errors).toEqual([]);
  });

  it("files_details_say_how_a_scan_was_read_on_a_phone", async () => {
    const host = await openFilesHost(browser, backend, COMPACT);
    page = host.page;

    // A press held long enough opens the file's actions.
    const name = page.getByText("Brief.pdf", { exact: true });
    await name.waitFor();
    await name.evaluate((el) => {
      const { x, y } = el.getBoundingClientRect();
      el.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, pointerType: "touch", clientX: x + 5, clientY: y + 5 }));
    });
    await page.getByRole("dialog").getByRole("button", { name: "Details" }).tap();
    const said = page.locator("aside[aria-label=Details]").getByText("Partly read. Search finds the words of some pages");
    await said.waitFor();

    const box = (await said.boundingBox())!;
    expect(box.x >= 0 && box.x + box.width <= COMPACT.width).toBe(true);
    expect(host.errors).toEqual([]);
  });
});
