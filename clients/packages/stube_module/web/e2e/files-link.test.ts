import { existsSync } from "node:fs";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { type Api, type Backend, FILES_DIST, SESSION, SHELL_DIST, startBackend } from "./backend.ts";
import { filesHostPage, openFilesHost, toolbar } from "./files-host.ts";

const WIDE = { width: 1024, height: 768 };
const COMPACT = { width: 390, height: 844, hasTouch: true };

const id = (kind: string, n: number): string =>
  `stube:files:${kind}:0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`;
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

const HOME = node(id("folder", 1), "Home");
const REPORTS = node(id("folder", 2), "Reports");
const MINE = node(id("file", 10), "Mine.pdf");
const OTHER = node(id("file", 11), "Other.pdf");
const NOTE = { ...node(id("file", 12), "Trip.md"), media_type: "text/markdown" };
const NODES = [HOME, REPORTS, MINE, OTHER, NOTE];

const api: Api = ({ path }) => {
  const { pathname } = new URL(path, "http://stube.test");
  if (pathname === `/api/files/v1/files/${local(NOTE.id)}/content`)
    return { type: "text/markdown", body: "# Route" };
  if (pathname === "/api/files/v1/spaces")
    return { body: { items: [{ id: "sp_home", kind: "home", name: null, root: HOME.id, state: "s1" }] } };
  const stat = /^\/api\/files\/v1\/nodes\/([^/]+)(\/path)?$/.exec(pathname);
  if (stat) {
    const target = NODES.find((n) => local(n.id) === stat[1]);
    if (stat[2]) return { body: { items: target === HOME || !target ? [] : [HOME] } };
    return target ? { body: target } : undefined;
  }
  const children = /^\/api\/files\/v1\/folders\/([^/]+)\/children$/.exec(pathname);
  if (children) {
    const folder = NODES.find((n) => local(n.id) === children[1]);
    const items = folder === HOME ? [REPORTS] : folder === REPORTS ? [MINE, OTHER, NOTE] : [];
    return { body: { items, next_cursor: null, state: "s1" } };
  }
  if (pathname === "/api/v1/settings/files") return { body: { account: {} } };
  if (pathname === "/api/v1/activity") return { body: { orderedItems: [] } };
  if (pathname === "/api/v1/authz/check") return { body: { allowed: true } };
  return pathname.startsWith("/api/") ? { body: { items: [], next_cursor: null } } : undefined;
};

let browser: Browser;
let backend: Backend;
let page: Page;
let errors: string[];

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

/**
 * Opens Files in Reports. The page's clipboard keeps what is written to it and counts reads, so
 * the test sees both without being the one who reads; `refuse` makes the browser deny writes.
 */
async function openReports(size: { width: number; height: number; hasTouch?: boolean }, refuse = false): Promise<void> {
  ({ page, errors } = await openFilesHost(browser, backend, size));
  await page.evaluate((deny) => {
    const w = window as unknown as { __written: string[]; __reads: number };
    w.__written = [];
    w.__reads = 0;
    const clipboard = {
      writeText: async (text: string) => {
        if (deny) throw new DOMException("denied", "NotAllowedError");
        w.__written.push(text);
      },
      readText: async () => {
        w.__reads++;
        return "";
      },
      read: async () => {
        w.__reads++;
        return [];
      },
    };
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: clipboard });
  }, refuse);
  await page.getByText("Reports").first().waitFor();
  await page.getByText("Reports").first().dblclick();
  await option(MINE.name).waitFor();
}

const option = (name: string) => page.getByRole("option").filter({ hasText: name });
const detailsPane = () => page.locator("aside[aria-label=Details]");
const written = () => page.evaluate(() => (window as unknown as { __written: string[] }).__written);
const reads = () => page.evaluate(() => (window as unknown as { __reads: number }).__reads);

/** The origin the host page runs on, which is the address Hub's check compares. */
const link = (kind: string, n: number): string => `${backend.origin}/app/files/${kind}/${id(kind, n)}`;

describe("the real Files bundle copies a signed-in link in the host page", () => {
  it("details_copy_link_writes_the_canonical_link", async () => {
    await openReports(WIDE);
    await option(MINE.name).click();
    await page.getByRole("button", { name: "Details" }).click();
    await detailsPane().getByRole("button", { name: "Copy link" }).click();
    await detailsPane().getByText("Link copied.").waitFor();
    expect(await written()).toEqual([link("file", 10)]);

    // Another selection starts over.
    await option(OTHER.name).click();
    await detailsPane().getByRole("heading", { name: OTHER.name }).waitFor();
    expect(await detailsPane().getByText("Link copied.").count()).toBe(0);
    expect(await reads()).toBe(0);
    expect(backend.requests.filter((r) => r.method !== "GET" && r.path !== "/api/v1/authz/check")).toEqual([]);
    expect(errors).toEqual([]);
  });

  async function actions(name: string) {
    const row = option(name);
    await row.evaluate((el) => {
      const target = el.querySelector("[data-node]") ?? el;
      const box = target.getBoundingClientRect();
      target.dispatchEvent(
        new PointerEvent("pointerdown", { bubbles: true, pointerType: "touch", clientX: box.x + 10, clientY: box.y + 10 }),
      );
    });
    const sheet = page.getByRole("dialog");
    await sheet.getByRole("button", { name: "Details" }).waitFor();
    await row.evaluate((el) => {
      (el.querySelector("[data-node]") ?? el).dispatchEvent(
        new PointerEvent("pointerup", { bubbles: true, pointerType: "touch" }),
      );
    });
    return sheet;
  }

  it.each([COMPACT, {width: 820, height: 1180, hasTouch: true}])("edits a shared note by touch at $width", async (size) => {
    await openReports(size);
    const sheet = await actions(NOTE.name);
    await sheet.getByRole("button", {name: "Edit note"}).tap();
    const editor = page.getByRole("textbox", { name: /^Text of/ });
    await editor.waitFor();
    expect(await editor.innerText()).toContain("Route");
    await page.context().setOffline(true);
    await editor.fill("# Detour");
    await page.getByRole("button", {name:"Close", exact:true}).tap();
    await toolbar(page, "Resume note");
    expect(await editor.innerText()).toContain("Detour");
    const box = (await editor.boundingBox())!;
    expect(box.x + box.width).toBeLessThanOrEqual(size.width);
    expect(errors).toEqual([]);
  });

  /** Serves the note with a version, and takes a save once `reachable`. */
  async function serveNote() {
    const server = {
      reachable: false,
      puts: [] as { ifMatch: string | undefined; key: string | undefined }[],
    };
    await page.route("**/api/v1/uploads", (route) =>
      route.fulfill({ status: 201, headers: { location: "/api/v1/uploads/u1", "upload-offset": "0" } }),
    );
    await page.route("**/api/v1/uploads/u1", (route) =>
      route.fulfill({ status: 201, json: { blake3: "0".repeat(64) } }),
    );
    await page.route(`**/files/${local(NOTE.id)}/content`, (route) => {
      const headers = route.request().headers();
      if (route.request().method() === "GET")
        return route.fulfill({ body: "# Route", contentType: "text/markdown", headers: { etag: '"1"' } });
      server.puts.push({ ifMatch: headers["if-match"], key: headers["idempotency-key"] });
      return server.reachable
        ? route.fulfill({ json: { ...NOTE, parent: REPORTS.id }, headers: { etag: '"2"' } })
        : route.abort();
    });
    return server;
  }

  it("saves a locked draft over its own version after a reload", async () => {
    await openReports(COMPACT);
    const server = await serveNote();
    server.reachable = true;
    await (await actions(NOTE.name)).getByRole("button", { name: "Edit note" }).tap();
    const editor = page.getByRole("textbox", { name: /^Text of/ });
    await editor.fill("# Kept detour");
    await page.getByRole("button", { name: "Keep on device" }).tap({ timeout: 3000 });
    await page.getByLabel("Draft passphrase", { exact: true }).fill("separate synthetic test phrase");
    await page.getByRole("button", { name: "Lock draft" }).tap();
    await page.getByText("Locked copy saved on this device.").waitFor();
    await page.reload();
    await page.getByText("Reports").first().dblclick();
    await option(NOTE.name).waitFor();
    await toolbar(page, "Edit offline note");
    await page.getByLabel("Draft passphrase", { exact: true }).fill("separate synthetic test phrase");
    await page.getByRole("button", { name: "Unlock draft" }).tap();
    await page.getByRole("button", { name: "Save note" }).tap();
    await page.getByText("Saved Trip.md.").waitFor();
    expect(server.puts.map((put) => put.ifMatch)).toEqual(['"1"']);
  }, 60000);

  it("saves a shared note in place by touch", async () => {
    await openReports(COMPACT);
    const server = await serveNote();
    await (await actions(NOTE.name)).getByRole("button", { name: "Edit note" }).tap();
    await page.getByRole("textbox", { name: /^Text of/ }).fill("# Detour");
    const save = page.getByRole("button", { name: "Save note" });
    await save.tap();
    await page.getByText("Stube didn't confirm the save.", { exact: false }).waitFor();
    server.reachable = true;
    await save.tap();
    await page.getByText("Saved Trip.md.").waitFor();
    expect(new Set(server.puts.map((put) => `${put.ifMatch} ${put.key}`)).size).toBe(1);
    expect(server.puts[0]?.ifMatch).toBe('"1"');
    const box = (await save.boundingBox())!;
    expect(box.x + box.width).toBeLessThanOrEqual(COMPACT.width);
  });

  it("retries_recovery without losing edits and notices removal in another tab", async () => {
    await openReports(COMPACT);
    await page.route("**/DraftCopy-*.js", route => route.abort(), { times: 1 });
    await page.reload();
    await page.getByText("Reports").first().dblclick();
    await option(NOTE.name).waitFor();
    await (await actions(NOTE.name)).getByRole("button", { name: "Edit note" }).tap();
    const editor = page.getByRole("textbox", { name: /^Text of/ });
    await editor.fill("# Detour");
    await page.getByRole("button", { name: "Retry device storage" }).tap({ timeout: 3000 });
    await page.getByRole("button", { name: "Keep on device" }).tap({ timeout: 3000 });
    await page.getByLabel("Draft passphrase", { exact: true }).fill("separate synthetic test phrase");
    await page.getByRole("button", { name: "Lock draft" }).tap();
    const saved = page.getByText("Locked copy saved on this device.");
    await saved.waitFor();
    await page.getByRole("button", { name: "Update locked copy" }).tap();
    await page.getByLabel("Draft passphrase", { exact: true }).fill("replacement test phrase");
    await page.evaluate(() => { Storage.prototype.setItem = () => { throw new DOMException("Full"); }; });
    await page.getByRole("button", { name: "Confirm replacement" }).tap();
    await page.getByText("Replacement failed.", { exact: false }).waitFor();
    expect(await saved.isVisible()).toBe(false);
    await page.getByRole("button", { name: "Close", exact: true }).tap();
    await toolbar(page, "Resume note");
    await saved.waitFor();
    const opened = page.waitForEvent("popup");
    await page.evaluate(() => { window.open("about:blank"); });
    const peer = await opened;
    await peer.evaluate(async () => {
      const key = Object.keys(localStorage).find(key => key.startsWith("stube.files.note."))!;
      await new Promise<void>(ready => {
        void navigator.locks.request(key, async () => {
          ready();
          while (!(await navigator.locks.query()).pending?.some(lock => lock.name === key))
            await new Promise(resolve => setTimeout(resolve, 20));
          localStorage.removeItem(key);
        });
      });
    });
    await page.getByRole("button", { name: "Update locked copy" }).tap();
    await page.getByLabel("Draft passphrase", { exact: true }).fill("replacement test phrase");
    await page.getByRole("button", { name: "Confirm replacement" }).tap();
    await page.getByText("Working on device copy…").waitFor({ state: "hidden" });
    await peer.close();
    await page.getByText("Device copy changed. Close and reopen the editor.").waitFor();
    expect(await saved.isVisible()).toBe(false);
    expect(await editor.innerText()).toContain("Detour");
  }, 30000);

  it("recovers_encrypted_draft", async () => {
    await openReports(COMPACT);
    const sheet = await actions(NOTE.name);
    await sheet.getByRole("button", { name: "Edit note" }).tap();
    const editor = page.getByRole("textbox", { name: /^Text of/ });
    await editor.fill("# Private detour");
    await page.context().setOffline(true);
    await page.getByRole("button", { name: "Keep on device" }).tap({ timeout: 3000 });
    await page.getByLabel("Draft passphrase", { exact: true }).fill("separate synthetic test phrase");
    await page.getByRole("button", { name: "Lock draft" }).tap();
    await page.getByText("Locked copy saved on this device.").waitFor();
    await page.getByRole("button", { name: "Close", exact: true }).tap();
    await toolbar(page, "Resume note");
    await editor.fill("# Private detour updated");
    await page.getByText("Later edits are unsaved.").waitFor();
    await page.getByRole("button", { name: "Update locked copy" }).tap();
    await page.getByLabel("Draft passphrase", { exact: true }).fill("separate synthetic test phrase");
    await page.getByRole("button", { name: "Confirm replacement" }).tap();
    await page.getByText("Locked copy saved on this device.").waitFor();
    const stored = await page.evaluate(() => JSON.stringify({ ...localStorage }));
    expect(stored).toContain("AGE ENCRYPTED FILE");
    for (const secret of ["Private detour", NOTE.name, "separate synthetic test phrase"])
      expect(stored).not.toContain(secret);
    await page.context().setOffline(false);
    await page.reload();
    await page.getByText("Reports").first().dblclick();
    await option(NOTE.name).waitFor();
    await toolbar(page, "Edit offline note");
    await page.getByLabel("Draft passphrase", { exact: true }).fill("separate synthetic test phrase");
    await page.getByRole("button", { name: "Unlock draft" }).tap();
    await editor.waitFor();
    expect(await editor.innerText()).toContain("Private detour updated");
    await page.getByRole("button", { name: "Remove locked copy" }).tap();
    await page.getByRole("button", { name: "Confirm removal" }).tap();
    await page.getByText("Locked copy removed.").waitFor();
    expect(await page.evaluate(() => JSON.stringify({ ...localStorage }))).not.toContain("AGE ENCRYPTED FILE");
    expect(await editor.innerText()).toContain("Private detour updated");
    expect(errors).toEqual([]);
  }, 60000);

  it("dismisses_note_actions_when_hub_changes_folders", async () => {
    await openReports(COMPACT);
    const sheet = await actions(NOTE.name);
    await page.evaluate((path) => (window as any).__stubeBridgePush("route", { path }), `/folder/${HOME.id}`);
    await page.locator(`[data-node="${REPORTS.id}"]`).waitFor();
    expect(await sheet.count()).toBe(0);
    expect(errors).toEqual([]);
  });

  it("touch_member_role", async () => {
    await openReports(COMPACT);
    const subject = "stube:core:account:0190aa00-0000-7000-8000-000000000033";
    const grant = {
      id: "stube:core:share:0190aa00-0000-7000-8000-000000000034",
      subject,
      object: MINE,
      role: "editor",
      etag: '"1"',
    };
    await page.route("**/api/v1/household/members?*", (route) =>
      route.fulfill({ json: { items: [{ id: subject, display_name: "Grace", role: "member" }], next_cursor: null } }),
    );
    await page.route("**/api/v1/shares?object=*", (route) =>
      route.fulfill({ json: { items: [grant], next_cursor: null } }),
    );
    await page.route(`**/api/v1/shares/${grant.id}`, (route) => {
      grant.role = "viewer";
      grant.etag = '"2"';
      return route.fulfill({ json: grant });
    });
    const sheet = await actions(MINE.name);
    await sheet.getByRole("button", { name: "Details" }).tap();
    const role = detailsPane().getByRole("combobox", { name: "Access for Grace" });
    await role.tap();
    const patch = page.waitForRequest((request) => request.method() === "PATCH");
    await page.getByRole("option", { name: "Can view", exact: true }).tap();
    const request = await patch;
    expect(request.headers()["if-match"]).toBe('"1"');
    expect(request.postDataJSON()).toEqual({ role: "viewer" });
    await detailsPane().getByRole("button", { name: "Remove access" }).and(page.locator(":enabled")).waitFor();
    expect(await role.innerText()).toContain("Can view");
    expect(page.url()).toBe(`${backend.origin}/__host`);
    expect(errors).toEqual([]);
  });

  it("phone_actions_details_copy_link", async () => {
    await openReports(COMPACT);
    const sheet = await actions(MINE.name);
    await sheet.getByRole("button", { name: "Details" }).tap();
    const copy = detailsPane().getByRole("button", { name: "Copy link" });
    await copy.scrollIntoViewIfNeeded();
    const box = (await copy.boundingBox())!;
    expect(box.x).toBeGreaterThanOrEqual(0);
    expect(box.x + box.width).toBeLessThanOrEqual(COMPACT.width);
    expect(box.height).toBeGreaterThanOrEqual(24);
    await copy.tap();
    await detailsPane().getByText("Link copied.").waitFor();
    expect(await written()).toEqual([link("file", 10)]);
    expect(await reads()).toBe(0);
    expect(errors).toEqual([]);
  });

  it("refused_clipboard_shows_the_link_to_select", async () => {
    await openReports(COMPACT, true);
    await option(MINE.name).click();
    await toolbar(page, "Details");
    await detailsPane().getByRole("button", { name: "Copy link" }).click();
    const field = detailsPane().getByLabel("Link to Mine.pdf");
    await field.waitFor();
    expect(await field.inputValue()).toBe(link("file", 10));
    expect(await field.evaluate((el: HTMLInputElement) => el.readOnly)).toBe(true);
    const box = (await field.boundingBox())!;
    expect(box.x + box.width).toBeLessThanOrEqual(COMPACT.width);
    await field.focus();
    expect(await field.evaluate((el: HTMLInputElement) => el.value.slice(el.selectionStart!, el.selectionEnd!))).toBe(
      link("file", 10),
    );
    expect(await detailsPane().getByText(/could not be copied/).count()).toBe(1);
    expect(await written()).toEqual([]);
    expect(await reads()).toBe(0);
    expect(errors).toEqual([]);
  });
});
