import { existsSync } from "node:fs";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { afterEach, afterAll, beforeAll, describe, expect, it } from "vitest";
import {
  type Answer,
  type Api,
  type Backend,
  FILES_DIST,
  SESSION,
  SHELL_DIST,
  startBackend,
} from "./backend.ts";
import { filesHostPage, openFilesHost, type Posted } from "./files-host.ts";

const WIDE = { width: 1024, height: 768 };
const COMPACT = { width: 390, height: 844 };

const id = (kind: string, n: number): string =>
  `stube:files:${kind}:0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`;
const local = (globalId: string): string => globalId.split(":").at(-1)!;

const node = (nodeId: string, name: string, origin = "managed") => ({
  id: nodeId,
  kind: nodeId.includes(":folder:") ? "folder" : "file",
  name,
  size: nodeId.includes(":folder:") ? null : 52_428,
  media_type: nodeId.includes(":folder:") ? null : "application/pdf",
  modified_at: "2026-11-30T10:00:00Z",
  modified_by: SESSION.account_id,
  version: 1,
  origin,
  blake3: null,
  available: true,
});

const HOME = node(id("folder", 1), "Home");
const REPORTS = node(id("folder", 2), "Reports");
const ARCHIVE = node(id("folder", 3), "Archive");
const DISK = node(id("folder", 4), "Backup disk", "external");
const MINE = node(id("file", 10), "Mine.pdf");
const SHARED = node(id("file", 11), "Shared.pdf");
const OTHER = node(id("file", 12), "Other.pdf");
const FILES = [MINE, SHARED, OTHER];
const FOLDERS = new Map(
  [HOME, REPORTS, ARCHIVE, DISK].map((folder) => [folder.id, folder]),
);

/** A synthetic household that remembers what each `Idempotency-Key` did, as the server does. */
function household() {
  const moved = new Map<string, string>();
  const attempts: { file: string; key: string | undefined; parent: string }[] =
    [];
  const effects: { file: string; parent: string }[] = [];
  const answers = new Map<string, Answer>();
  const uploads = { created: 0, appended: 0, files: [] as unknown[] };
  const release: { resolve: () => void } = { resolve: () => undefined };
  const held = new Promise<void>((resolve) => (release.resolve = resolve));
  let blake3 = "";
  /** While set, the server applies a move and then loses its answer, as a dropped connection does. */
  const link = { down: false };
  /** Files the caller may not move, and files the server refuses with a 403. */
  const readOnly = new Set<string>();
  const forbidden = new Set<string>();

  const api: Api = ({ method, path, body, headers }) => {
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
    const nodeMatch = /^\/api\/files\/v1\/nodes\/([^/]+)(\/path)?$/.exec(
      pathname,
    );
    if (nodeMatch) {
      const target = [...FOLDERS.values(), ...FILES].find(
        (n) => local(n.id) === nodeMatch[1],
      );
      if (method === "PATCH" && target) {
        const { parent } = JSON.parse(body) as { parent: string };
        const key = headers["idempotency-key"] as string | undefined;
        attempts.push({ file: target.name, key, parent });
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
        // The first request with a key moves the file; a repeat gets the stored answer.
        if (key && !moved.has(key)) {
          moved.set(key, target.id);
          effects.push({ file: target.name, parent });
        }
        return link.down ? { drop: true } : { body: {} };
      }
      if (nodeMatch[2])
        return { body: { items: target === HOME || !target ? [] : [HOME] } };
      return target ? { body: target } : undefined;
    }
    const children = /^\/api\/files\/v1\/folders\/([^/]+)\/children$/.exec(
      pathname,
    );
    if (children) {
      const folder = [...FOLDERS.values()].find(
        (n) => local(n.id) === children[1],
      );
      const items =
        folder === HOME
          ? [REPORTS, ARCHIVE, DISK]
          : folder === REPORTS
            ? FILES
            : [];
      return { body: { items, next_cursor: null, state: "s1" } };
    }
    if (pathname === "/api/v1/authz/check") {
      const { permission, object } = JSON.parse(body) as {
        permission: string;
        object: string;
      };
      return {
        body: { allowed: !(permission === "delete" && readOnly.has(object)) },
      };
    }
    if (method === "POST" && pathname === "/api/v1/uploads") {
      uploads.created += 1;
      blake3 = String(headers["stube-blake3"] ?? "");
      return { status: 201, headers: { location: "/api/v1/uploads/u1" } };
    }
    if (method === "PATCH" && pathname === "/api/v1/uploads/u1") {
      uploads.appended += 1;
      // The upload stays in flight until the test lets it finish.
      return { status: 201, body: { blake3 }, until: held };
    }
    if (method === "POST" && pathname === "/api/files/v1/files") {
      uploads.files.push(JSON.parse(body));
      return { status: 201, body: { id: id("file", 99) } };
    }
    if (pathname === "/api/v1/settings/files") return { body: { account: {} } };
    if (pathname === "/api/v1/activity") return { body: { orderedItems: [] } };
    return pathname.startsWith("/api/")
      ? { body: { items: [], next_cursor: null } }
      : undefined;
  };
  return {
    api,
    attempts,
    effects,
    uploads,
    release,
    link,
    readOnly,
    forbidden,
    answers,
  };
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
  world.release.resolve();
  await page?.close();
  world = household();
});

afterAll(async () => {
  await browser?.close();
  await backend?.close();
});

/** Opens Files in Reports at `size`. */
async function openReports(size: {
  width: number;
  height: number;
  hasTouch?: boolean;
}): Promise<void> {
  ({ page, posted, errors } = await openFilesHost(browser, backend, size));
  await page.getByText("Reports").first().waitFor();
  await page.getByText("Reports").first().dblclick();
  await page.getByText(MINE.name).first().waitFor();
}

const option = (name: string) =>
  page.getByRole("option").filter({ hasText: name });
const dialog = () => page.locator("dialog[open]");
const moveButton = () =>
  page.getByRole("button", { name: "Move to…", exact: true });
const patches = () => world.attempts;
const toasts = () =>
  posted.filter((m) => m.method === "toast").map((m) => m.args["message"]);

/** In the open dialog, walks from the folder the items are in to `Archive`. */
async function chooseArchive(): Promise<void> {
  await dialog().getByRole("button", { name: "Up" }).click();
  await dialog().getByRole("button", { name: "Archive" }).click();
  await dialog().getByText("Home / Archive", { exact: true }).waitFor();
}

describe("Move to… in the real Files bundle in the host page", () => {
  it("files_move_keeps_current_folder_visible_on_phone", async () => {
    await openReports(COMPACT);
    await option(MINE.name).click();
    await moveButton().waitFor();
    for (const width of [390, 320]) {
      await page.setViewportSize({ ...COMPACT, width });
      const folder = page.getByRole("navigation", { name: "Breadcrumb" }).getByText("Reports");
      await expect.poll(() => folder.evaluate((item) => {
        const label = item.getBoundingClientRect();
        const trail = item.closest(".trail")!.getBoundingClientRect();
        return label.left >= trail.left && label.right <= trail.right;
      })).toBe(true);
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
      for (const button of [moveButton(), page.getByRole("button", { name: "More", exact: true })]) {
        const box = (await button.boundingBox())!;
        expect(box.x + box.width).toBeLessThanOrEqual(width);
      }
    }
  });

  it("files_resize_preserves_upload_and_move_retry_key", async () => {
    // The connection drops after the server applied the move: every attempt loses its answer.
    world.link.down = true;
    await openReports(WIDE);

    // An upload is under way.
    await page.getByRole("button", { name: "Upload", exact: true }).click();
    const chooser = page.waitForEvent("filechooser");
    await page.getByRole("menuitem", { name: "Upload files" }).click();
    await (
      await chooser
    ).setFiles({
      name: "notes.txt",
      mimeType: "text/plain",
      buffer: Buffer.from("remember the milk"),
    });
    await expect.poll(() => world.uploads.appended).toBe(1);

    await option(MINE.name).click();
    await moveButton().click();
    await chooseArchive();
    await dialog().getByRole("button", { name: "Move here" }).click();
    await dialog().getByRole("alert").waitFor();
    expect(await dialog().getByRole("alert").textContent()).toContain(
      "Mine.pdf could not be moved",
    );

    // The window shrinks and grows while the dialog waits: nothing is lost.
    await page.setViewportSize(COMPACT);
    await page.setViewportSize(WIDE);
    expect(await dialog().isVisible()).toBe(true);
    const lost = world.attempts.length;
    expect(lost).toBeGreaterThanOrEqual(3);
    world.link.down = false;
    await dialog().getByRole("button", { name: "Try again" }).click();
    await dialog().waitFor({ state: "detached" });

    // One request key through every attempt, one move; the list lost the file and the selection with it.
    const keys = new Set(world.attempts.map((a) => a.key));
    expect(world.attempts).toHaveLength(lost + 1);
    expect(keys.size).toBe(1);
    expect([...keys][0]).toMatch(/^"[0-9a-f-]{36}"$/);
    expect(world.effects).toEqual([{ file: MINE.name, parent: ARCHIVE.id }]);
    expect(await option(MINE.name).count()).toBe(0);
    expect(toasts()).toContain("Mine.pdf moved to Archive.");

    // The upload kept its one request through all of it, and finishes once.
    expect(world.uploads).toMatchObject({ created: 1, appended: 1 });
    world.release.resolve();
    await expect.poll(() => world.uploads.files.length).toBe(1);
    expect(world.uploads).toMatchObject({ created: 1, appended: 1 });
    expect(errors).toEqual([]);
  });

  it("files_read_only_selection_cannot_move", async () => {
    world.readOnly.add(SHARED.id);
    world.forbidden.add(OTHER.id);
    await openReports(WIDE);

    // The caller may not move this one: the dialog says so and sends nothing.
    await option(SHARED.name).click();
    await moveButton().click();
    await chooseArchive();
    await dialog().getByText("permission").first().waitFor();
    expect(
      await dialog().getByRole("button", { name: "Move here" }).isDisabled(),
    ).toBe(true);
    await dialog().getByRole("button", { name: "Cancel" }).click();
    await dialog().waitFor({ state: "detached" });

    // The server refuses this one: its own problem is shown, and the file stays selected in place.
    await option(OTHER.name).click();
    await moveButton().click();
    await chooseArchive();
    await dialog().getByRole("button", { name: "Move here" }).click();
    await dialog()
      .getByRole("alert")
      .getByText("You can't move this file")
      .waitFor();
    await dialog().getByRole("button", { name: "Cancel" }).click();
    await dialog().waitFor({ state: "detached" });
    expect(await option(OTHER.name).getAttribute("aria-selected")).toBe("true");
    expect(world.effects).toEqual([]);
    expect(errors).toEqual([]);
  });

  it("files_move_to_refuses_invalid_destinations", async () => {
    await openReports(WIDE);
    await option(MINE.name).click();
    await moveButton().click();

    // The folder the file is in.
    await dialog().getByText("already in this folder").waitFor();
    expect(
      await dialog().getByRole("button", { name: "Move here" }).isDisabled(),
    ).toBe(true);

    // An external disk.
    await dialog().getByRole("button", { name: "Up" }).click();
    await dialog().getByRole("button", { name: "Backup disk" }).click();
    await dialog().getByText("external disk").first().waitFor();
    expect(
      await dialog().getByRole("button", { name: "Move here" }).isDisabled(),
    ).toBe(true);
    expect(patches()).toEqual([]);
    expect(errors).toEqual([]);
  });

  it("files_move_to_works_by_touch_and_keyboard_without_drag", async () => {
    // Touch at a compact width: a held press offers the action; no drag is involved.
    await openReports({ ...COMPACT, hasTouch: true });
    const row = option(SHARED.name);
    await row.waitFor();
    await row.evaluate((el) => {
      const target = el.querySelector("[data-node]") ?? el;
      const box = target.getBoundingClientRect();
      target.dispatchEvent(
        new PointerEvent("pointerdown", {
          bubbles: true,
          pointerType: "touch",
          clientX: box.x + 10,
          clientY: box.y + 10,
        }),
      );
    });
    const sheet = dialog();
    await sheet.getByRole("button", { name: "Move to…" }).waitFor();
    await row.evaluate((el) => {
      (el.querySelector("[data-node]") ?? el).dispatchEvent(
        new PointerEvent("pointerup", { bubbles: true, pointerType: "touch" }),
      );
    });
    await sheet.getByRole("button", { name: "Move to…" }).tap();
    await dialog().getByRole("heading", { name: "Move to…" }).waitFor();
    expect(await dialog().textContent()).toContain("Shared.pdf from Reports");
    await chooseArchiveByTap();
    await dialog().getByRole("button", { name: "Move here" }).tap();
    await dialog().waitFor({ state: "detached" });
    expect(world.effects).toEqual([{ file: SHARED.name, parent: ARCHIVE.id }]);
    expect(toasts()).toContain("Shared.pdf moved to Archive.");
    await page.close();

    // Keyboard at a wide width.
    await openReports(WIDE);
    await option(OTHER.name).click();
    await moveButton().focus();
    await page.keyboard.press("Enter");
    await dialog().waitFor();
    // Focus is in the dialog, and Escape gives it back without moving anything.
    expect(await dialog().locator(":focus").count()).toBe(1);
    await page.keyboard.press("Escape");
    await dialog().waitFor({ state: "detached" });
    expect(await option(OTHER.name).getAttribute("aria-selected")).toBe("true");
    expect(world.effects).toHaveLength(1);

    // Focus returns to the button that opened it, which is also when the dialog has settled.
    await expect.poll(() => moveButton().evaluate((el) => el.matches(":focus"))).toBe(true);
    await page.keyboard.press("Enter");
    await dialog().waitFor();
    await dialog().getByRole("button", { name: "Up" }).focus();
    await page.keyboard.press("Enter");
    await dialog().getByRole("button", { name: "Archive" }).focus();
    await page.keyboard.press("Enter");
    await dialog().getByText("Home / Archive", { exact: true }).waitFor();
    await dialog().getByRole("button", { name: "Move here" }).focus();
    await page.keyboard.press("Enter");
    await dialog().waitFor({ state: "detached" });
    expect(world.effects.at(-1)).toEqual({
      file: OTHER.name,
      parent: ARCHIVE.id,
    });
    // Focus stays in the window, on the list, not on the page.
    await expect.poll(() => page.locator("[role=listbox]:focus").count()).toBe(1);
    expect(errors).toEqual([]);
  });
});

async function chooseArchiveByTap(): Promise<void> {
  await dialog().getByRole("button", { name: "Up" }).tap();
  await dialog().getByRole("button", { name: "Archive" }).tap();
  await dialog().getByText("Home / Archive", { exact: true }).waitFor();
}
