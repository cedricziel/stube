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
import { filesHostPage, openFilesHost, toolbar } from "./files-host.ts";

const WIDE = { width: 1024, height: 600 };

const id = (kind: string, n: number): string =>
  `stube:files:${kind}:0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`;
const local = (globalId: string): string => globalId.split(":").at(-1)!;

const node = (nodeId: string, name: string, media_type: string | null) => ({
  id: nodeId,
  kind: nodeId.includes(":folder:") ? "folder" : "file",
  name,
  size: nodeId.includes(":folder:") ? null : 64,
  media_type,
  modified_at: "2026-11-30T10:00:00Z",
  modified_by: SESSION.account_id,
  version: 1,
  origin: "managed",
  blake3: null,
  available: true,
});

const HOME = node(id("folder", 1), "Home", null);
const REPORTS = node(id("folder", 2), "Reports", null);
const SUB = node(id("folder", 3), "Sub", null);
const NOTES = Array.from({ length: 60 }, (_, i) =>
  node(
    id("file", 100 + i),
    `note-${String(i + 1).padStart(2, "0")}.txt`,
    "text/plain",
  ),
);
const SONG = node(id("file", 200), "Alpha song.wav", "audio/wav");
const SECRET = node(id("file", 201), "Alpha secret.txt", "text/plain");
const MY_FILE = node(id("file", 202), "my notes.txt", "text/plain");
const FILES = [...NOTES, SONG, SECRET, MY_FILE];
const NODES = [HOME, REPORTS, SUB, ...FILES];

/** One second of 8 kHz mono silence: a real audio file for a real `<audio controls>`. */
function wav(): Buffer {
  const data = Buffer.alloc(8000, 128);
  const header = Buffer.alloc(44);
  header.write("RIFF", 0);
  header.writeUInt32LE(36 + data.length, 4);
  header.write("WAVEfmt ", 8);
  header.writeUInt32LE(16, 16);
  header.writeUInt16LE(1, 20);
  header.writeUInt16LE(1, 22);
  header.writeUInt32LE(8000, 24);
  header.writeUInt32LE(8000, 28);
  header.writeUInt16LE(1, 32);
  header.writeUInt16LE(8, 34);
  header.write("data", 36);
  header.writeUInt32LE(data.length, 40);
  return Buffer.concat([header, data]);
}

/** A synthetic household: listings, file stats and content, and which paths it was asked for. */
function household() {
  const listed: string[] = [];
  const content: string[] = [];
  const api: Api = ({ method, path }) => {
    if (method !== "GET") return undefined;
    const { pathname } = new URL(path, "http://stube.test");
    if (pathname === "/api/files/v1/spaces")
      return {
        body: {
          items: [
            {
              id: "sp_home",
              kind: "home",
              name: null,
              root: HOME.id,
              state: "s1",
            },
          ],
        },
      };
    const stat = /^\/api\/files\/v1\/nodes\/([^/]+)(\/path)?$/.exec(pathname);
    if (stat) {
      const target = NODES.find((n) => local(n.id) === stat[1]);
      if (stat[2])
        return { body: { items: target === HOME || !target ? [] : [HOME] } };
      if (target === SECRET)
        return {
          status: 403,
          type: "application/problem+json",
          body: {
            type: "urn:stube:problem:forbidden",
            title: "You can't open this file",
            status: 403,
          },
        };
      return target ? { body: target } : undefined;
    }
    const children = /^\/api\/files\/v1\/folders\/([^/]+)\/children$/.exec(
      pathname,
    );
    if (children) {
      listed.push(children[1]!);
      const folder = NODES.find((n) => local(n.id) === children[1]);
      const items =
        folder === HOME ? [REPORTS] : folder === REPORTS ? [SUB, ...FILES] : [];
      return { body: { items, next_cursor: null, state: "s1" } };
    }
    const file = /^\/api\/files\/v1\/files\/([^/]+)\/content$/.exec(pathname);
    if (file) {
      const target = FILES.find((n) => local(n.id) === file[1]);
      content.push(target?.name ?? file[1]!);
      if (target === SONG) return { type: "audio/wav", body: wav() };
      return { type: "text/plain", body: `Contents of ${target?.name ?? "?"}` };
    }
    if (pathname === "/api/v1/settings/files") return { body: { account: {} } };
    if (pathname === "/api/v1/activity") return { body: { orderedItems: [] } };
    return pathname.startsWith("/api/")
      ? { body: { items: [], next_cursor: null } }
      : undefined;
  };
  return { api, listed, content };
}

let browser: Browser;
let backend: Backend;
let world: ReturnType<typeof household>;
let page: Page;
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

async function openReports(): Promise<void> {
  ({ page, errors } = await openFilesHost(browser, backend, WIDE));
  await page.getByText("Reports").first().waitFor();
  await page.getByText("Reports").first().dblclick();
  await page.getByText(NOTES[0]!.name).first().waitFor();
}

const option = (name: string) =>
  page.getByRole("option").filter({ hasText: name });
const list = () => page.getByRole("listbox");
const preview = () => page.getByRole("region", { name: /^Preview of / });
const selected = () =>
  page.getByRole("option", { selected: true }).allTextContents();

/** Where the keyboard is in the list: scroll, focused row and whether the list holds focus. */
const state = () =>
  list().evaluate((el) => {
    // The window may live in a shadow root, where `document` is the host page.
    const root = el.getRootNode() as Document | ShadowRoot;
    return {
      scrollTop: el.scrollTop,
      active:
        root
          .getElementById(el.getAttribute("aria-activedescendant") ?? "")
          ?.textContent?.trim() ?? null,
      focused: root.activeElement === el,
    };
  });

/**
 * Moves down with the keyboard, which selects as it goes and scrolls the list. One row a press,
 * each waited for: the list drops the rows it has scrolled past, so a press too many cannot be
 * seen and would never be undone.
 */
async function walkTo(name: string): Promise<void> {
  const target = NOTES.findIndex((note) => note.name === name);
  if (target < 0) throw new Error(`walkTo only walks the notes, not ${name}`);
  await option(NOTES[0]!.name).click();
  for (const next of NOTES.slice(1, target + 1)) {
    await page.keyboard.press("ArrowDown");
    await expect
      .poll(async () => (await state()).active, {
        message: `ArrowDown should have reached ${next.name}`,
        timeout: 10_000,
      })
      .toContain(next.name);
  }
  await option(name).click();
}

describe("Space previews in the real Files bundle in the host page", () => {
  it("space_toggles_preview", async () => {
    await openReports();
    await walkTo("note-45.txt");
    await page.keyboard.press("ArrowUp");
    await page.keyboard.press("ArrowDown");
    const before = await state();
    expect(before.scrollTop).toBeGreaterThan(0);
    expect(before.focused).toBe(true);
    expect(await selected()).toHaveLength(1);
    const listings = world.listed.length;

    await page.keyboard.press("Space");
    await preview().waitFor();
    expect(await preview().getAttribute("aria-label")).toBe(
      "Preview of note-45.txt",
    );
    await preview().getByText("Contents of note-45.txt").waitFor();
    // It covers exactly the window the folder fills.
    expect(await preview().boundingBox()).toEqual(
      await page.locator(".layout").boundingBox(),
    );
    // The folder is behind the preview, out of reach of the keyboard and of a screen reader.
    expect(
      await page.locator(".layout").evaluate((el) => (el as HTMLElement).inert),
    ).toBe(true);
    expect(
      await preview().evaluate((el) =>
        el.contains((el.getRootNode() as Document | ShadowRoot).activeElement),
      ),
    ).toBe(true);

    await page.keyboard.press("Space");
    await preview().waitFor({ state: "detached" });
    expect(await state()).toEqual(before);
    expect(await selected()).toHaveLength(1);
    expect(await option("note-45.txt").getAttribute("aria-selected")).toBe(
      "true",
    );
    // The same folder, listed once: nothing reloaded or navigated.
    expect(world.listed).toHaveLength(listings);
    expect(world.content).toEqual(["note-45.txt"]);

    // The same way back with Escape and with the preview's own button.
    await page.keyboard.press("Space");
    await preview().waitFor();
    await page.keyboard.press("Escape");
    await preview().waitFor({ state: "detached" });
    expect(await state()).toEqual(before);
    await page.keyboard.press("Space");
    await preview().getByRole("button", { name: "Close preview" }).click();
    await preview().waitFor({ state: "detached" });
    expect(await state()).toEqual(before);
    expect(errors).toEqual([]);
  });

  it("space_leaves_media_controls_and_fields_alone", async () => {
    await openReports();
    await option(SONG.name).click();
    await page.keyboard.press("Space");
    const audio = preview().locator("audio");
    await audio.waitFor();
    await audio.focus();
    await page.keyboard.press("Space");
    // The player took the key; the preview is still open and the file is neither closed nor changed.
    expect(await preview().count()).toBe(1);
    await page.keyboard.press("Escape");
    await preview().waitFor({ state: "detached" });
    expect(await state().then((s) => s.focused)).toBe(true);

    // A name field in a dialog types spaces; the list behind it never sees them.
    await page.keyboard.press("F2");
    const dialog = page.locator("dialog[open]");
    const field = dialog.locator("input");
    await field.waitFor();
    await field.fill("");
    await field.pressSequentially("new name");
    expect(await field.inputValue()).toBe("new name");
    expect(await preview().count()).toBe(0);
    await page.keyboard.press("Escape");
    await dialog.waitFor({ state: "detached" });
    expect(await preview().count()).toBe(0);
    expect(errors).toEqual([]);
  });

  it("space_keeps_selecting_in_the_ways_it_always_did", async () => {
    await openReports();
    await option(NOTES[0]!.name).click();
    // Focus moves without selecting; Space adds that item, so there is no preview yet.
    await page.keyboard.press("Control+ArrowDown");
    await page.keyboard.press("Space");
    expect(await selected()).toEqual([
      expect.stringContaining("note-01.txt"),
      expect.stringContaining("note-02.txt"),
    ]);
    expect(await preview().count()).toBe(0);
    // Ctrl+Space and Shift+Space toggle the focused item, selected or not.
    await page.keyboard.press("Control+Space");
    await page.keyboard.press("Shift+Space");
    await page.keyboard.press("Shift+Space");
    expect(await selected()).toEqual([expect.stringContaining("note-01.txt")]);
    expect(await preview().count()).toBe(0);

    // A folder is not previewed: Space keeps toggling its selection.
    await option("Sub").click();
    await page.keyboard.press("Space");
    expect(await selected()).toEqual([]);
    expect(await preview().count()).toBe(0);

    // Space inside a type-ahead run is part of the name, not a preview. A run ends half a second
    // after its last key, so the page's clock stands still while the keys arrive.
    await page.clock.setFixedTime(new Date());
    for (const key of "my n")
      await page.keyboard.press(key === " " ? "Space" : key);
    expect(await state().then((s) => s.active)).toContain("my notes.txt");
    expect(await preview().count()).toBe(0);
  });

  it("denied_preview_says_why_and_space_returns_to_the_list", async () => {
    await openReports();
    await option(SECRET.name).click();
    await page.keyboard.press("Space");
    await preview().getByText("You can't open this file").waitFor();
    expect(await preview().locator("pre").count()).toBe(0);
    expect(world.content).toEqual([]);
    await page.keyboard.press("Space");
    await preview().waitFor({ state: "detached" });
    expect(await selected()).toEqual([expect.stringContaining(SECRET.name)]);
    expect(await state().then((s) => s.focused)).toBe(true);
    expect(errors).toEqual([]);
  });
});

const PHONE = { width: 390, height: 844, hasTouch: true };

async function enterReports() {
  await option(REPORTS.name).tap();
  await option(NOTES[0]!.name).waitFor();
}

it("hub_recovery", async () => {
  const api = world.api;
  const versions = `/api/files/v1/files/${local(NOTES[0]!.id)}/versions`;
  let version = 1;
  world.api = (req) => {
    if (!req.path.startsWith(versions)) return api(req);
    if (req.method === "POST") {
      if (
        req.path !== `${versions}/${version}/restore` ||
        req.headers["if-match"] !== JSON.stringify(String(version + 1)) ||
        !req.headers["idempotency-key"]
      )
        return { status: 412 };
      version++;
    }
    return {
      body: {
        content_etag: JSON.stringify(String(version + 1)),
        previous: { version, size: 1024, replaced_at: "2026-11-30T10:00:00Z" },
      },
    };
  };
  ({ page, errors } = await openFilesHost(browser, backend, PHONE));
  await enterReports();
  const row = option(NOTES[0]!.name);
  const box = (await row.boundingBox())!;
  const touch = await page.context().newCDPSession(page);
  await touch.send("Input.dispatchTouchEvent", {
    type: "touchStart",
    touchPoints: [{ x: box.x + box.width / 2, y: box.y + box.height / 2 }],
  });
  const details = page
    .getByRole("dialog")
    .getByRole("button", { name: "Details" });
  await details.waitFor();
  await touch.send("Input.dispatchTouchEvent", {
    type: "touchEnd",
    touchPoints: [],
  });
  await details.tap();
  for (const name of [
    "Restore previous save",
    "Restore",
    "Undo restore",
    "Restore",
  ])
    await page.getByRole("button", { name, exact: true }).tap();
  await page.getByText("Restore undone.").waitFor();
  expect(version).toBe(3);
  expect(page.url()).toBe(backend.origin + "/__host");
  expect(errors).toEqual([]);
});

it.each(["managed", "external"])("hub_downloads_%s_folder_by_id", async (origin) => {
  const api = world.api;
  world.api = (req) => {
    const reply = api(req);
    return req.path === `/api/files/v1/nodes/${local(REPORTS.id)}`
      ? { ...reply, body: { ...REPORTS, origin } }
      : reply;
  };
  const host = await openFilesHost(browser, backend, PHONE, (message) =>
    message.method === "objects.save" ? { result: { saved: true } } : undefined,
  );
  page = host.page;
  await enterReports();
  await toolbar(page, "Details");
  await page.getByRole("button", { name: "Download ZIP" }).tap();
  await expect
    .poll(() =>
      host.posted.filter((m) => m.method === "objects.save").map((m) => m.args),
    )
    .toEqual([{ object: REPORTS.id }]);
  expect(page.url()).toBe(backend.origin + "/__host");
  expect(host.errors).toEqual([]);
});

function askingToShareReports(body: string) {
  const check = JSON.parse(body) as { permission: string; object: string };
  return check.permission === "share" && check.object === REPORTS.id;
}

it.each(["member", "guest"])(
  "Hub creates and revokes %s access",
  async (kind) => {
    const api = world.api;
    const member = kind === "member";
    const route = member ? "/api/v1/shares" : "/api/v1/share-links";
    const account = "stube:core:account:0190aa00-0000-7000-8000-000000000009";
    const ref = `stube:core:${member ? "share" : "link"}:0190aa00-0000-7000-8000-000000000061`;
    const object = {
      id: REPORTS.id,
      type: "files/folder",
      title: REPORTS.name,
      icon: "folder",
      updated_at: REPORTS.modified_at,
      deep_link: "/files/folder/" + REPORTS.id,
    };
    const url = "https://stube.test/s/#synthetic";
    const grant = {
      id: ref,
      object,
      role: member ? "editor" : "uploader",
      created_by: SESSION.account_id,
      created_at: REPORTS.modified_at,
      ...(member ? { subject: account } : { has_password: false }),
    };
    let created: { expires_at?: string } | undefined;
    let revoked = false;
    world.api = (req) => {
      const path = req.path.split("?")[0];
      if (path === "/api/v1/authz/check")
        return { body: { allowed: !member || askingToShareReports(req.body) } };
      if (path === "/api/v1/household/members")
        return {
          body: {
            items: [{ id: account, display_name: "Grace", role: "member" }],
            next_cursor: null,
          },
        };
      if (path === route) {
        if (req.method === "POST") {
          created = JSON.parse(req.body);
          return {
            status: 201,
            body: member
              ? grant
              : { ...grant, expires_at: created?.expires_at, url },
          };
        }
        return {
          body: {
            items:
              created && !revoked
                ? [{ ...grant, expires_at: created.expires_at ?? null }]
                : [],
            next_cursor: null,
          },
        };
      }
      if (path === route + "/" + ref && req.method === "DELETE") {
        revoked = true;
        return { status: 204 };
      }
      return api(req);
    };
    ({ page, errors } = await openFilesHost(browser, backend, PHONE));
    await enterReports();
    const button = (name: string) =>
      page.getByRole("button", { name, exact: true });
    if (member) {
      await toolbar(page, "Details");
      await page.getByRole("combobox", { name: "Access" }).tap();
      await page.getByRole("option", { name: "Can edit" }).tap();
      await button("Share").tap();
      await button("Remove access for Grace").tap();
      await button("Remove access for Grace").waitFor({ state: "detached" });
    } else {
      const requests = async () => {
        await toolbar(page, "File requests");
      };
      await requests();
      await button("Create upload link").tap();
      expect(
        await page.getByLabel("Upload link", { exact: true }).inputValue(),
      ).toBe(url);
      await button("Done").tap();
      await requests();
      const revoke = button("Revoke request 00000061 for Reports");
      await revoke.waitFor();
      expect(
        await page.getByLabel("Upload link", { exact: true }).count(),
      ).toBe(0);
      await revoke.tap();
      await page
        .getByText("Request revoked. Received files are still in the folder.")
        .waitFor();
    }
    expect(created).toMatchObject({
      object: REPORTS.id,
      role: grant.role,
      ...(member ? { subject: account } : { expires_at: expect.any(String) }),
    });
    await expect.poll(() => revoked).toBe(true);
    expect(page.url()).toBe(backend.origin + "/__host");
    expect(errors).toEqual([]);
  },
);

it.each(["on the folder", "on the space too"])(
  "Hub hides the folder audience when sharing is denied %s",
  async (where) => {
    const everywhere = where === "on the space too";
    const api = world.api;
    const calls: string[] = [];
    world.api = (req) => {
      const path = req.path.split("?")[0]!;
      if (path === "/api/v1/authz/check")
        return { body: { allowed: !(everywhere || askingToShareReports(req.body)) } };
      // The list asks with `objects=` for who may share the space; Details asks about one `object=`.
      if (
        ((path === "/api/v1/shares" || path === "/api/v1/share-links") &&
          (everywhere || req.path.includes("?object="))) ||
        path === "/api/v1/household/members"
      )
        calls.push(req.path);
      return api(req);
    };
    ({ page, errors } = await openFilesHost(browser, backend, PHONE));
    await enterReports();
    await toolbar(page, "Details");
    await page
      .getByText("Only people who can share this item see who has access.")
      .waitFor();
    expect(
      await page.getByRole("button", { name: "Share", exact: true }).count(),
    ).toBe(0);
    expect(calls).toEqual([]);
    expect(errors).toEqual([]);
  },
);
