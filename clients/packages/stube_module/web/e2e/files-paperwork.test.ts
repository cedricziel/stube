import { existsSync } from "node:fs";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { type Api, type Backend, FILES_DIST, SHELL_DIST, startBackend } from "./backend.ts";
import { filesHostPage, openFilesHost } from "./files-host.ts";
import { letterPhotos } from "./letter-photos.ts";

const COMPACT = { width: 390, height: 844, hasTouch: true };
const id = (n: number): string => `stube:files:folder:0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`;
const folder = (n: number, name: string) => ({ id: id(n), kind: "folder", name, version: 1, origin: "managed", available: true });

let pdf = "";
const api: Api = ({ method, path, body }) => {
  const { pathname } = new URL(path, "http://stube.test");
  const at = `${method} ${pathname}`;
  if (at === "GET /api/files/v1/spaces")
    return { body: { items: [{ id: "sp_home", kind: "home", name: null, root: id(1), state: "s1" }] } };
  if (/^GET \/api\/files\/v1\/nodes\/[^/]+$/.test(at)) return { body: folder(1, "Home") };
  if (at === "POST /api/v1/authz/check") return { body: { allowed: true } };
  if (at === "POST /api/files/v1/folders") return { status: 201, body: folder(2, "Paperwork") };
  if (at === "POST /api/v1/uploads") return { status: 201, headers: { location: "/api/v1/uploads/u1" } };
  if (at === "PATCH /api/v1/uploads/u1") {
    pdf += body;
    return { status: 201, body: { blake3: "00".repeat(32) } };
  }
  if (at === "POST /api/files/v1/files") return { status: 201, body: { name: (JSON.parse(body) as { name: string }).name } };
  return method === "GET" && pathname.startsWith("/api/") ? { body: { items: [], next_cursor: null, state: "s1" } } : undefined;
};

let browser: Browser;
let backend: Backend;
let page: Page;

beforeAll(async () => {
  if (!existsSync(join(SHELL_DIST, "importmap.json")) || !existsSync(join(FILES_DIST, "stube-bundle.json")))
    throw new Error("The shell and the Files bundle are not built: run `make web` first");
  backend = await startBackend({ hostPage: filesHostPage(), api });
  browser = await chromium.launch();
});

afterAll(async () => {
  await browser?.close();
  await backend?.close();
});

describe("Add paperwork in the real Files bundle in the host page", () => {
  it("a_letter_is_added_on_a_phone", async () => {
    const host = await openFilesHost(browser, backend, COMPACT);
    page = host.page;
    const sent = (path: string) => backend.requests.filter((r) => r.method === "POST" && r.path === path);
    await page.getByRole("button", { name: "Add", exact: true }).tap();
    await page.getByRole("menuitem", { name: "Add paperwork" }).tap();
    const dialog = page.getByRole("dialog", { name: "Add paperwork" });
    await dialog.getByText("Home / Paperwork").waitFor();
    // The browser itself reads both: the JPEG as it is, the PNG drawn as a JPEG.
    await dialog.locator("input[type=file]").setInputFiles(await letterPhotos(page));
    await dialog.getByText("Page 2", { exact: true }).waitFor();
    await dialog.getByRole("button", { name: "Move page 2 up" }).tap();
    for (const control of await dialog.getByRole("button").all()) {
      const box = (await control.boundingBox())!;
      expect(box.x >= 0 && box.x + box.width <= COMPACT.width).toBe(true);
    }
    await dialog.getByRole("textbox", { name: "Name" }).fill("Water bill");
    await dialog.getByRole("button", { name: "Add letter" }).tap();
    await expect.poll(() => sent("/api/files/v1/files").length).toBe(1);

    expect(JSON.parse(sent("/api/files/v1/folders")[0]!.body)).toMatchObject({ parent: id(1), name: "Paperwork" });
    expect(JSON.parse(sent("/api/files/v1/files")[0]!.body)).toMatchObject({ parent: id(2), name: "Water bill.pdf" });
    expect(pdf.startsWith("%PDF-1.4")).toBe(true);
    expect(pdf).toContain("/Count 2");
    await dialog.waitFor({ state: "hidden" });
    expect(host.errors).toEqual([]);
  });
});
