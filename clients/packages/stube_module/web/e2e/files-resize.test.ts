import { existsSync } from "node:fs";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { afterEach, beforeAll, afterAll, describe, expect, it } from "vitest";
import { type Api, type Backend, FILES_DIST, SESSION, SHELL_DIST, startBackend } from "./backend.ts";
import { filesHostPage, openFilesHost, type Posted, toolbar } from "./files-host.ts";

const WIDE = { width: 1024, height: 768 };
const COMPACT = { width: 390, height: 844 };

const id = (kind: string, n: number): string =>
  `stube:files:${kind}:0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`;
const HOME = id("folder", 1);
const REPORTS = id("folder", 2);
const local = (globalId: string): string => globalId.split(":").at(-1)!;

const node = (nodeId: string, name: string) => ({
  id: nodeId,
  kind: nodeId.includes(":folder:") ? "folder" : "file",
  name,
  size: nodeId.includes(":folder:") ? null : 52_428,
  media_type: nodeId.includes(":folder:") ? null : "application/pdf",
  modified_at: "2026-11-30T10:00:00Z",
  modified_by: SESSION.account_id,
  version: 1,
  origin: "managed",
  blake3: null,
  available: true,
});

/** Enough rows that the list scrolls at both sizes. */
const REPORT_FILES = Array.from({ length: 60 }, (_, n) =>
  node(id("file", 100 + n), `Report ${String(n + 1).padStart(2, "0")}.pdf`),
);
const PICKED = REPORT_FILES[18]!;

const api: Api = ({ pathname }) => {
  if (pathname === "/api/files/v1/spaces")
    return { body: { items: [{ id: "sp_home", kind: "home", name: null, root: HOME, state: "s1" }] } };
  if (pathname === `/api/files/v1/nodes/${local(HOME)}`) return { body: node(HOME, "Home") };
  if (pathname === `/api/files/v1/nodes/${local(REPORTS)}`) return { body: node(REPORTS, "Reports") };
  if (pathname === `/api/files/v1/nodes/${local(REPORTS)}/path`) return { body: { items: [node(HOME, "Home")] } };
  if (pathname.endsWith("/path")) return { body: { items: [] } };
  if (pathname === `/api/files/v1/folders/${local(HOME)}/children`)
    return { body: { items: [node(REPORTS, "Reports")], next_cursor: null, state: "s1" } };
  if (pathname === `/api/files/v1/folders/${local(REPORTS)}/children`)
    return { body: { items: REPORT_FILES, next_cursor: null, state: "s1" } };
  if (pathname === "/api/v1/settings/files") return { body: { account: {} } };
  if (pathname === "/api/v1/activity") return { body: { orderedItems: [] } };
  if (pathname === "/api/v1/authz/check") return { body: { allowed: true } };
  return pathname.startsWith("/api/") ? { body: { items: [], next_cursor: null } } : undefined;
};

let browser: Browser;
let backend: Backend;
let page: Page;
let posted: Posted[];
let errors: string[];

beforeAll(async () => {
  if (!existsSync(join(SHELL_DIST, "importmap.json")) || !existsSync(join(FILES_DIST, "stube-bundle.json")))
    throw new Error("The shell and the Files bundle are not built: run `make web` first");
  backend = await startBackend({ hostPage: filesHostPage(), api: (request) => api({ ...request, pathname: new URL(request.path, "http://stube.test").pathname }) });
  browser = await chromium.launch();
});

afterEach(async () => {
  await page?.close();
});

afterAll(async () => {
  await browser?.close();
  await backend?.close();
});

/** Opens Files in Reports at `size`, marking the window so a remount shows. */
async function openReports(size: { width: number; height: number }): Promise<void> {
  ({ page, posted, errors } = await openFilesHost(browser, backend, size));
  await page.getByText("Reports").first().waitFor();
  await page.getByText("Reports").first().dblclick();
  await page.getByText(REPORT_FILES[0]!.name).first().waitFor();
  await page.evaluate(() => ((window as any).__mounted = true));
}

const row = (name: string) => page.locator(`[data-node="${REPORT_FILES.find((f) => f.name === name)!.id}"]`);
const listbox = () => page.locator("[role=listbox]").first();
const scrollTop = () => listbox().evaluate((el) => el.scrollTop);
/** Scrolls the list the way a person does, so the scroll handlers run, and waits until it has moved. */
async function scrollList(): Promise<number> {
  await listbox().hover();
  await listbox().evaluate((el) => {
    (window as any).__scrolled = new Promise((resolve) => { el.addEventListener("scroll", resolve, { once: true }); });
  });
  await page.mouse.wheel(0, 600);
  // The browser scrolls after the wheel call returns, later on a busy machine.
  await page.evaluate(() => (window as any).__scrolled.then(() => undefined));
  const scrolled = await scrollTop();
  expect(scrolled).toBeGreaterThan(0);
  return scrolled;
}
const detailsPane = () => page.locator("aside[aria-label=Details]");
const listRequests = (folder: string) =>
  backend.requests.filter((r) => r.path.startsWith(`/api/files/v1/folders/${local(folder)}/children`)).length;

describe("the real Files bundle across a resize in the host page", () => {
  it("files_resize_keeps_folder_selection_and_scroll", async () => {
    await openReports(WIDE);
    const scrolled = await scrollList();
    await row(PICKED.name).click();
    await page.getByRole("button", { name: "Details" }).click();
    await detailsPane().waitFor();
    await expect.poll(scrollTop).toBe(scrolled);
    const loads = listRequests(REPORTS);
    const navigations = posted.filter((m) => m.method === "navigate").length;

    // Compact: one pane, the selected file's details; the folder is not given up.
    await page.setViewportSize(COMPACT);
    await expect.poll(() => row(PICKED.name).isVisible()).toBe(false);
    expect(await detailsPane().getByRole("heading", { name: PICKED.name }).isVisible()).toBe(true);

    // Wide again: the same folder, the same selection, the details of the same file, the same scroll.
    await page.setViewportSize(WIDE);
    await expect.poll(() => row(PICKED.name).isVisible()).toBe(true);
    expect(await row(PICKED.name).locator("xpath=ancestor::*[@role='option']").getAttribute("aria-selected")).toBe("true");
    expect(await detailsPane().getByRole("heading", { name: PICKED.name }).isVisible()).toBe(true);
    await expect.poll(scrollTop).toBe(scrolled);

    // The same page: not remounted, nothing reloaded, nowhere navigated.
    expect(await page.evaluate(() => (window as any).__mounted)).toBe(true);
    expect(posted.filter((m) => m.method === "ready")).toHaveLength(1);
    expect(posted.filter((m) => m.method === "failed")).toEqual([]);
    expect(posted.filter((m) => m.method === "navigate")).toHaveLength(navigations);
    expect(listRequests(REPORTS)).toBe(loads);
    // Resizing changes nothing: the only POSTs are the details' read-only permission checks.
    expect(backend.requests.filter((r) => r.method !== "GET" && r.path !== "/api/v1/authz/check")).toEqual([]);
    expect(errors).toEqual([]);
  });

  it("files_compact_details_returns_to_same_folder", async () => {
    await openReports(COMPACT);
    const loads = listRequests(REPORTS);
    const scrolled = await scrollList();
    await row(PICKED.name).click();
    await toolbar(page, "Details");
    await detailsPane().waitFor();
    expect(await row(PICKED.name).isVisible()).toBe(false);

    // Closing the details shows Reports where it was left, not its parent.
    const navigations = posted.filter((m) => m.method === "navigate").length;
    await page.getByRole("button", { name: "Close details" }).click();
    await detailsPane().waitFor({ state: "detached" });
    await expect.poll(() => row(PICKED.name).isVisible()).toBe(true);
    expect(await row(PICKED.name).locator("xpath=ancestor::*[@role='option']").getAttribute("aria-selected")).toBe("true");
    await expect.poll(scrollTop).toBe(scrolled);
    expect(posted.filter((m) => m.method === "navigate")).toHaveLength(navigations);
    expect(listRequests(REPORTS)).toBe(loads);

    // Only the next step leaves for the parent; in the app's page it reads as going up.
    await page.getByRole("button", { name: "Up a folder" }).click();
    await expect
      .poll(() => posted.filter((m) => m.method === "navigate").at(-1)?.args["path"])
      .toBe(`/folder/${HOME}`);
    expect(errors).toEqual([]);
  });
});
