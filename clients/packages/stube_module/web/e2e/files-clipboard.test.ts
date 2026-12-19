import { existsSync } from "node:fs";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import {
  type Api,
  type Backend,
  FILES_DIST,
  SESSION,
  SHELL_DIST,
  startBackend,
} from "./backend.ts";
import { filesHostPage, openFilesHost, type Posted } from "./files-host.ts";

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
const ARCHIVE = node(id("folder", 3), "Archive");
const MINE = node(id("file", 10), "Mine.pdf");
const SHARED = node(id("file", 11), "Shared.pdf");
const FILES = [MINE, SHARED];
const FOLDERS = [HOME, REPORTS, ARCHIVE];

/** A synthetic household that records the moves and copies it was asked for. */
function household() {
  const requests: { kind: "move" | "copy"; file: string; parent: string }[] = [];
  const forbidden = new Set<string>();
  const api: Api = ({ method, path, body }) => {
    const { pathname } = new URL(path, "http://stube.test");
    if (pathname === "/api/files/v1/spaces")
      return {
        body: {
          items: [
            { id: "sp_home", kind: "home", name: null, root: HOME.id, state: "s1" },
          ],
        },
      };
    const copy = /^\/api\/files\/v1\/nodes\/([^/]+)\/copy$/.exec(pathname);
    const nodeMatch = /^\/api\/files\/v1\/nodes\/([^/]+)(\/path)?$/.exec(pathname);
    const target = (copy ?? nodeMatch) &&
      [...FOLDERS, ...FILES].find((n) => local(n.id) === (copy ?? nodeMatch)![1]);
    if (method === "POST" && copy && target) {
      const { parent } = JSON.parse(body) as { parent: string };
      requests.push({ kind: "copy", file: target.name, parent });
      return { status: 201, body: {} };
    }
    if (nodeMatch) {
      if (method === "PATCH" && target) {
        const { parent } = JSON.parse(body) as { parent: string };
        requests.push({ kind: "move", file: target.name, parent });
        if (forbidden.has(target.id))
          return {
            status: 403,
            headers: { "content-type": "application/problem+json" },
            body: {
              type: "urn:stube:problem:forbidden",
              title: "You can't move this file",
              status: 403,
            },
          };
        return { body: {} };
      }
      if (nodeMatch[2])
        return { body: { items: target === HOME || !target ? [] : [HOME] } };
      return target ? { body: target } : undefined;
    }
    const children = /^\/api\/files\/v1\/folders\/([^/]+)\/children$/.exec(pathname);
    if (children) {
      const folder = FOLDERS.find((n) => local(n.id) === children[1]);
      const items =
        folder === HOME ? [REPORTS, ARCHIVE] : folder === REPORTS ? FILES : [];
      return { body: { items, next_cursor: null, state: "s1" } };
    }
    if (pathname === "/api/v1/settings/files") return { body: { account: {} } };
    if (pathname === "/api/v1/activity") return { body: { orderedItems: [] } };
    return pathname.startsWith("/api/")
      ? { body: { items: [], next_cursor: null } }
      : undefined;
  };
  return { api, requests, forbidden };
}

let browser: Browser;
let backend: Backend;
let world: ReturnType<typeof household>;
let page: Page;
let posted: Posted[];
let errors: string[];

beforeAll(async () => {
  if (
    !existsSync(join(SHELL_DIST, "importmap.json")) ||
    !existsSync(join(FILES_DIST, "stube-bundle.json"))
  )
    throw new Error(
      "The shell and the Files bundle are not built: run `make web` first",
    );
  world = household();
  backend = await startBackend({
    hostPage: filesHostPage(),
    api: (request) => world.api(request),
  });
  browser = await chromium.launch();
});

afterEach(async () => {
  await page?.close();
  world = household();
});

afterAll(async () => {
  await browser?.close();
  await backend?.close();
});

const option = (name: string) =>
  page.getByRole("option").filter({ hasText: name });
const toasts = () =>
  posted.filter((m) => m.method === "toast").map((m) => m.args["message"]);

/** Opens Files in Reports, with the item list focused as after a click on a row. */
async function openReports(): Promise<void> {
  ({ page, posted, errors } = await openFilesHost(browser, backend, {
    width: 1024,
    height: 768,
  }));
  await page.getByText("Reports").first().waitFor();
  await page.getByText("Reports").first().dblclick();
  await option(MINE.name).waitFor();
}

/** Opens `folder`, listed in Home, by its row. */
async function enter(folder: string): Promise<void> {
  await page
    .getByRole("navigation", { name: "Breadcrumb" })
    .getByText("Home", { exact: true })
    .click();
  await option(folder).waitFor();
  await option(folder).dblclick();
  await page
    .getByRole("navigation", { name: "Breadcrumb" })
    .getByText(folder, { exact: true })
    .waitFor();
}

describe("Clipboard keys in the real Files bundle in the host page", () => {
  it("files_cut_and_paste_moves_with_the_keyboard", async () => {
    await openReports();
    await option(MINE.name).click();
    await page.keyboard.press("ControlOrMeta+x");
    await expect.poll(toasts).toContain(
      "Mine.pdf cut. Open a folder and paste to move it.",
    );
    // Cutting deletes nothing and sends nothing.
    expect(world.requests).toEqual([]);
    expect(await option(MINE.name).count()).toBe(1);

    await enter("Archive");
    await page.keyboard.press("ControlOrMeta+v");
    await expect.poll(() => world.requests).toEqual([
      { kind: "move", file: MINE.name, parent: ARCHIVE.id },
    ]);
    await expect.poll(toasts).toContain("Mine.pdf moved to Archive.");
    expect(errors).toEqual([]);
  });

  it("files_copy_and_paste_copies_and_text_fields_keep_their_keys", async () => {
    await openReports();
    await option(SHARED.name).click();

    // Renaming is text editing: Ctrl+X empties the field and cuts no item.
    await page.keyboard.press("F2");
    const field = page.getByRole("dialog").getByRole("textbox");
    await field.waitFor();
    await page.keyboard.press("ControlOrMeta+a");
    await page.keyboard.press("ControlOrMeta+x");
    expect(await field.inputValue()).toBe("");
    await page.keyboard.press("Escape");
    await field.waitFor({ state: "detached" });
    expect(toasts()).toEqual([]);

    await option(SHARED.name).click();
    await page.keyboard.press("ControlOrMeta+c");
    await expect.poll(toasts).toContain(
      "Shared.pdf copied. Open a folder and paste to add a copy.",
    );
    await enter("Archive");
    await page.keyboard.press("ControlOrMeta+v");
    await expect.poll(() => world.requests).toEqual([
      { kind: "copy", file: SHARED.name, parent: ARCHIVE.id },
    ]);
    await expect.poll(toasts).toContain("Shared.pdf copied to Archive.");
    expect(errors).toEqual([]);
  });

  it("files_paste_refused_by_the_server_says_why", async () => {
    world.forbidden.add(MINE.id);
    await openReports();
    await option(MINE.name).click();
    await page.keyboard.press("ControlOrMeta+x");
    await enter("Archive");
    await page.keyboard.press("ControlOrMeta+v");
    await expect.poll(toasts).toContain(
      "Mine.pdf could not be moved: You can't move this file",
    );
    expect(errors).toEqual([]);
  });
});
