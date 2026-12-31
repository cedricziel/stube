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

const LETTER = "0190aa00-0000-7000-8000-000000000009";
const letter = {
  id: `stube:files:file:${LETTER}`,
  kind: "file",
  name: "Phone bill.pdf",
  size: 1024,
  media_type: "application/pdf",
  modified_at: "2026-12-01T10:00:00Z",
  version: 1,
  origin: "managed",
  available: true,
};
const PAPERWORK = `/api/files/v1/nodes/${LETTER}/paperwork`;
let values: unknown = { supplier: "Stadtwerke", document_date: "2026-11-03", amount_minor: 8240, currency: "EUR" };

const SUGGESTED = { supplier: "Waterworks", document_date: "2026-12-01", amount_minor: 123450, currency: "EUR" };

const bill = (n: number, name: string, supplier: string, document_date: string, amount_minor: number) => ({
  ...letter,
  id: `stube:files:file:0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`,
  name,
  parent: id(1),
  paperwork: { supplier, document_date, amount_minor, currency: "EUR" },
});
const BILLS = [
  bill(21, "Water 2026.pdf", "Waterworks", "2026-02-14", 23310),
  bill(22, "Electricity November.pdf", "Stadtwerke", "2026-11-03", 8420),
  bill(23, "Dentist.pdf", "Dr. Example", "2025-06-30", 14600),
];
const NOTHING = { supplier: null, document_date: null, amount_minor: null, currency: null };
/** Letters that nobody described yet, and what they got since. */
const BARE = [bill(31, "Scan 1.pdf", "", "", 0), bill(32, "Scan 2.pdf", "", "", 0)].map((each) => ({
  ...each,
  paperwork: NOTHING as Record<keyof typeof NOTHING, unknown>,
}));
/** The core search, as far as the list of paperwork asks it. */
function search(query: URLSearchParams): unknown {
  const bare = BARE.filter(({ paperwork }) => paperwork.supplier === null);
  if (query.has("facet.paperwork_details"))
    return { items: bare.map(({ id }) => ({ id, type: "files/file" })), facets: [], facets_exact: true, next_cursor: null };
  const year = query.get("facet.paperwork_year") ?? "";
  const items = BILLS.filter(({ paperwork }) => paperwork.document_date.startsWith(year));
  const values = ["2025", "2026"].map((value) => ({ value, count: 1 }));
  return {
    items: items.map((each) => ({ id: each.id, type: "files/file", title: each.name })),
    facets: query.has("facets")
      ? [{ key: "paperwork_year", values }, { key: "paperwork_details", values: [{ value: "none", count: bare.length }] }]
      : [],
    facets_exact: true,
    next_cursor: null,
  };
}

let pdf = "";
const api: Api = ({ method, path, body }) => {
  const { pathname } = new URL(path, "http://stube.test");
  const at = `${method} ${pathname}`;
  if (at === "GET /api/files/v1/spaces")
    return { body: { items: [{ id: "sp_home", kind: "home", name: null, root: id(1), state: "s1" }] } };
  if (pathname === PAPERWORK) {
    if (method === "PUT") values = JSON.parse(body);
    if (method === "DELETE") {
      values = null;
      return { status: 204, body: "" };
    }
    return { body: { paperwork: values, etag: '"1"', can_edit: true, suggested: values ? null : SUGGESTED } };
  }
  const described = BARE.find((each) => pathname === `/api/files/v1/nodes/${each.id.split(":").at(-1)!}/paperwork`);
  if (described) {
    if (method === "PUT") described.paperwork = JSON.parse(body) as typeof described.paperwork;
    return { body: { paperwork: described.paperwork, etag: '"1"', can_edit: true, suggested: SUGGESTED } };
  }
  if (pathname === "/api/v1/search") return { body: search(new URL(path, "http://stube.test").searchParams) };
  if (pathname === "/api/files/v1/nodes/stat") {
    const { ids } = JSON.parse(body) as { ids: string[] };
    return { body: { items: [...BILLS, ...BARE].filter((bill) => ids.includes(bill.id)), not_found: [] } };
  }
  if (at === "GET /api/v1/activity") return { body: { orderedItems: [] } };
  if (at.endsWith("/changes")) return { body: { created: [], updated: [], destroyed: [], new_state: "s1", has_more: false } };
  if (at.startsWith("GET /api/files/v1/folders/")) return { body: { items: [letter], next_cursor: null, state: "s1" } };
  if (/^GET \/api\/files\/v1\/nodes\/[^/]+$/.test(at)) return { body: folder(1, "Home") };
  if (at === "POST /api/v1/authz/check") return { body: { allowed: true } };
  if (at === "POST /api/files/v1/folders") return { status: 201, body: folder(2, "Paperwork") };
  if (at === "POST /api/v1/uploads") return { status: 201, headers: { location: "/api/v1/uploads/u1" } };
  if (at === "PATCH /api/v1/uploads/u1") {
    pdf += body;
    return { status: 201, body: { blake3: "00".repeat(32) } };
  }
  if (at === "POST /api/files/v1/files") return { status: 201, body: { ...letter, name: (JSON.parse(body) as { name: string }).name } };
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
    await dialog.getByLabel("Amount").fill("12,34");
    await dialog.getByRole("button", { name: "Add letter" }).tap();
    await expect.poll(() => sent("/api/files/v1/files").length).toBe(1);

    expect(JSON.parse(sent("/api/files/v1/folders")[0]!.body)).toMatchObject({ parent: id(1), name: "Paperwork" });
    expect(JSON.parse(sent("/api/files/v1/files")[0]!.body)).toMatchObject({ parent: id(2), name: "Water bill.pdf" });
    expect(pdf.startsWith("%PDF-1.4")).toBe(true);
    expect(pdf).toContain("/Count 2");
    await dialog.waitFor({ state: "hidden" });
    await expect.poll(() => values).toMatchObject({ amount_minor: 1234, currency: "EUR" });
    values = { supplier: "Stadtwerke", document_date: "2026-11-03", amount_minor: 8240, currency: "EUR" };
    expect(host.errors).toEqual([]);
  });
  it("values_are_corrected_on_a_phone", async () => {
    const host = await openFilesHost(browser, backend, COMPACT);
    page = host.page;
    const name = page.getByText("Phone bill.pdf", { exact: true });
    await name.waitFor();
    // A press held long enough opens the file's actions.
    await name.evaluate((el) => {
      const { x, y } = el.getBoundingClientRect();
      el.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, pointerType: "touch", clientX: x + 5, clientY: y + 5 }));
    });
    await page.getByRole("dialog").getByRole("button", { name: "Details" }).tap();
    const paperwork = page.getByRole("region", { name: "Paperwork" });
    await paperwork.getByText("€82.40").waitFor();
    await paperwork.getByRole("button", { name: "Edit" }).tap();
    await paperwork.getByLabel("Amount").fill("84,20");
    for (const control of await paperwork.locator("input, button, [role=combobox]").all()) {
      const box = (await control.boundingBox())!;
      expect(box.x >= 0 && box.x + box.width <= COMPACT.width).toBe(true);
    }
    await paperwork.getByRole("button", { name: "Save" }).tap();
    await paperwork.getByText("€84.20").waitFor();

    const sent = backend.requests.filter((r) => r.method === "PUT" && r.path === PAPERWORK);
    expect(sent.slice(-1).map((r) => JSON.parse(r.body) as unknown)).toEqual([
      { supplier: "Stadtwerke", document_date: "2026-11-03", amount_minor: 8420, currency: "EUR" },
    ]);

    await paperwork.getByRole("button", { name: "Edit" }).tap();
    await paperwork.getByRole("button", { name: "Remove from paperwork" }).tap();
    await paperwork.getByRole("button", { name: "Undo" }).tap();
    await paperwork.getByText("€84.20").waitFor();
    // The bundle runs in a shadow root, so the button itself is asked.
    const edit = paperwork.getByRole("button", { name: "Edit" });
    await expect.poll(() => edit.evaluate((el) => el.matches(":focus"))).toBe(true);

    // Without values, what was found in the letter waits in the form until the person saves it.
    await edit.tap();
    await paperwork.getByRole("button", { name: "Remove from paperwork" }).tap();
    await paperwork.getByRole("button", { name: "Add sender, date and amount" }).tap();
    await expect.poll(() => paperwork.getByText(/^Suggested/).count()).toBe(3);
    expect(values).toBeNull();
    await paperwork.getByLabel("Sender").fill("Waterworks North");
    await expect.poll(() => paperwork.getByText(/^Suggested/).count()).toBe(2);
    await paperwork.getByRole("button", { name: "Save" }).tap();
    await paperwork.getByText("€1,234.50").waitFor();
    expect(values).toEqual({ ...SUGGESTED, supplier: "Waterworks North" });
    expect(host.errors).toEqual([]);
  });

  it("letters_are_described_on_a_phone", async () => {
    const host = await openFilesHost(browser, backend, COMPACT);
    page = host.page;
    await page.getByRole("button", { name: "More" }).tap();
    await page.getByRole("menuitem", { name: "Paperwork", exact: true }).tap();
    await page.getByRole("checkbox", { name: "Without details" }).tap();
    await page.getByRole("button", { name: "Add details to Scan 1.pdf" }).filter({ visible: true }).tap();
    const dialog = page.getByRole("dialog", { name: "Add details" });
    await expect.poll(() => dialog.getByText(/^Suggested/).count()).toBe(3);
    for (const control of await dialog.locator("input, button, [role=combobox]").all()) {
      const box = (await control.boundingBox())!;
      expect(box.x >= 0 && box.x + box.width <= COMPACT.width && box.y + box.height <= COMPACT.height).toBe(true);
    }
    await dialog.getByRole("button", { name: "Save and next" }).tap();
    await dialog.getByText("Scan 2.pdf", { exact: true }).waitFor();
    await dialog.getByLabel("Sender").fill("School");
    await dialog.getByRole("button", { name: "Save and next" }).tap();
    await page.getByRole("dialog", { name: "All done" }).getByRole("button", { name: "Close" }).tap();
    await page.getByText("Every letter has a sender, a date or an amount.").waitFor();
    expect(BARE.map(({ paperwork }) => paperwork.supplier)).toEqual(["Waterworks", "School"]);
    expect(host.errors).toEqual([]);
  });

  it("paperwork_is_listed_on_a_phone", async () => {
    const host = await openFilesHost(browser, backend, COMPACT);
    page = host.page;
    await page.getByRole("button", { name: "More" }).tap();
    await page.getByRole("menuitem", { name: "Paperwork", exact: true }).tap();
    await page.getByRole("button", { name: "Dentist.pdf", exact: true }).waitFor();
    await page.getByRole("combobox", { name: "Year" }).tap();
    await page.getByRole("option", { name: "2026" }).tap();
    await page.getByRole("button", { name: "Dentist.pdf", exact: true }).waitFor({ state: "detached" });
    // The newest letter first, and what a narrow table hides in columns stands below the name.
    const names = page.getByRole("table").getByRole("button", { name: /\.pdf$/ }).filter({ hasText: ".pdf" });
    expect((await names.allTextContents()).map((name) => name.trim())).toEqual(["Electricity November.pdf", "Water 2026.pdf"]);
    for (const text of ["Stadtwerke", "Nov 3, 2026", "€84.20"])
      await page.getByText(text).filter({ visible: true }).waitFor();
    await page.getByRole("button", { name: "Download list" }).waitFor();
    expect(await page.getByText("To download this list, open Files in a browser.").count()).toBe(0);
    for (const control of await page.locator("table button, .paperwork button, .paperwork input").filter({ visible: true }).all()) {
      const box = (await control.boundingBox())!;
      expect(box.x >= 0 && box.x + box.width <= COMPACT.width).toBe(true);
    }
    expect(host.errors).toEqual([]);
  });

  it("saves_the_paperwork_table_on_a_phone", async () => {
    const host = await openFilesHost(browser, backend, COMPACT, (message) =>
      message.method === "objects.saveText" ? { result: { saved: true } } : undefined,
    );
    page = host.page;
    await page.getByRole("button", { name: "More" }).tap();
    await page.getByRole("menuitem", { name: "Paperwork", exact: true }).tap();
    await page.getByRole("button", { name: "Dentist.pdf", exact: true }).waitFor();
    await page.getByRole("combobox", { name: "Year" }).tap();
    await page.getByRole("option", { name: "2026" }).tap();
    await page.getByRole("button", { name: "Dentist.pdf", exact: true }).waitFor({ state: "detached" });
    await page.getByRole("button", { name: "Download list" }).tap();

    await expect.poll(() => host.posted.filter((message) => message.method === "objects.saveText").length).toBe(1);
    const message = host.posted.find((each) => each.method === "objects.saveText")!;
    expect(Object.keys(message.args).sort()).toEqual(["name", "text", "type"]);
    expect(message.args["name"]).toBe("Paperwork 2026.csv");
    expect(message.args["type"]).toBe("text/csv");
    const text = message.args["text"] as string;
    expect(text.startsWith('\uFEFF"Name","Folder","Sender","Date","Amount","Currency","Link"\r\n')).toBe(true);
    expect(text).toContain('"Electricity November.pdf"');
    expect(text).toContain('"Water 2026.pdf"');
    expect(text).toContain('"84.20"');
    expect(host.errors).toEqual([]);
  });

  it("the_paperwork_list_fits_in_german_at_360_px", async () => {
    const german = await startBackend({ hostPage: filesHostPage({ route: "/paperwork", locale: "de-x-formal" }), api });
    try {
      const host = await openFilesHost(browser, german, { width: 360, height: 740, hasTouch: true });
      page = host.page;
      await page.getByRole("button", { name: "Electricity November.pdf", exact: true }).waitFor();
      await page.getByRole("button", { name: "Liste herunterladen" }).waitFor();
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(360);
      for (const control of await page
        .locator("table button, .paperwork button, .paperwork input, .paperwork [role=combobox]")
        .filter({ visible: true })
        .all()) {
        const box = (await control.boundingBox())!;
        expect(box.x >= 0 && box.x + box.width <= 360).toBe(true);
      }
      expect(host.errors).toEqual([]);
    } finally {
      await german.close();
    }
  });

  it("an_older_hub_keeps_the_hint", async () => {
    const older = await startBackend({ hostPage: filesHostPage({ contractVersion: "1.5.0", saveText: false }), api });
    try {
      const host = await openFilesHost(browser, older, COMPACT);
      page = host.page;
      await page.getByRole("button", { name: "More" }).tap();
      await page.getByRole("menuitem", { name: "Paperwork", exact: true }).tap();
      await page.getByRole("button", { name: "Electricity November.pdf", exact: true }).waitFor();
      await page.getByText("To download this list, open Files in a browser.").waitFor();
      expect(await page.getByRole("button", { name: "Download list" }).count()).toBe(0);
      expect(host.errors).toEqual([]);
    } finally {
      await older.close();
    }
  });
});
