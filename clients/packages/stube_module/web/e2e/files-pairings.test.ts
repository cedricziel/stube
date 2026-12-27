import { existsSync } from "node:fs";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { afterEach, afterAll, beforeAll, describe, expect, it } from "vitest";
import {
  type Api,
  type Backend,
  FILES_DIST,
  SESSION,
  SHELL_DIST,
  startBackend,
} from "./backend.ts";
import {
  filesHostPage,
  openFilesHost,
  toolbar,
  type Posted,
} from "./files-host.ts";

const WIDE = { width: 1024, height: 768 };
const COMPACT = { width: 390, height: 844, hasTouch: true };

const HOME = "0190aa00-0000-7000-8000-000000000001";
const HOME_FOLDER = `stube:files:folder:${HOME}`;
const WORK_MAC = "0190aa00-0000-7000-8000-000000def456";
const HOME_MAC = "0190aa00-0000-7000-8000-000000abc123";
const PAIRINGS = `/api/files/v1/folders/${HOME}/sync-pairings`;

/** A synthetic household with two Macs that report for Home. */
function household() {
  const world = { denied: false, state: "reported", stops: [] as string[] };
  const at = (ago: number): string => new Date(Date.now() - ago).toISOString();
  const api: Api = ({ method, path }) => {
    const { pathname } = new URL(path, "http://stube.test");
    const node = {
      id: HOME_FOLDER,
      kind: "folder",
      name: "",
      size: null,
      media_type: null,
      modified_at: "2026-11-30T10:00:00Z",
      modified_by: SESSION.account_id,
      version: 1,
      origin: "managed",
      blake3: null,
      available: true,
    };
    if (pathname === "/api/files/v1/spaces")
      return {
        body: {
          items: [
            {
              id: "sp_home",
              kind: "home",
              name: null,
              root: HOME_FOLDER,
              state: "s1",
            },
          ],
        },
      };
    if (pathname === `/api/files/v1/nodes/${HOME}`) return { body: node };
    if (pathname === `/api/files/v1/nodes/${HOME}/path`)
      return { body: { items: [] } };
    if (pathname === `/api/files/v1/folders/${HOME}/children`)
      return { body: { items: [], next_cursor: null, state: "s1" } };
    if (/^\/api\/v1\/(shares|share-links)$/.test(pathname) && method === "GET")
      return { body: { items: [], next_cursor: null } };
    if (pathname === `/api/files/v1/folders/${HOME}/sync-report`)
      return { body: { state: "unknown", received_at: null, stale: true } };
    const stop = new RegExp(`^${PAIRINGS}/([^/]+)/stop$`).exec(pathname);
    if (pathname !== PAIRINGS && !stop) return undefined;
    if (world.denied)
      return {
        status: 404,
        type: "application/problem+json",
        body: {
          type: "urn:stube:problem:not-found",
          title: "Not found",
          status: 404,
        },
      };
    if (method === "POST" && stop) {
      world.stops.push(stop[1]!);
      world.state = "stop_requested";
      return { body: { state: world.state } };
    }
    return {
      body: {
        items: [
          {
            pairing_id: HOME_MAC,
            label: "home",
            received_at: at(10_000),
            stale: false,
            state: "reported",
          },
          {
            pairing_id: WORK_MAC,
            label: "work",
            received_at: at(200_000),
            stale: true,
            state: world.state,
          },
        ],
      },
    };
  };
  return { api, world };
}

let browser: Browser;
let backend: Backend;
let current = household();
let page: Page;
let posted: Posted[];
let errors: string[];

beforeAll(async () => {
  for (const file of [join(SHELL_DIST, "importmap.json"), join(FILES_DIST, "stube-bundle.json")]) {
    if (!existsSync(file))
      throw new Error(`${file} is missing: build the web bundles first (\`make web\`)`);
  }
  backend = await startBackend({ hostPage: filesHostPage(), api: (request) => current.api(request) });
  browser = await chromium.launch();
});
afterEach(async () => {
  await page?.close();
  current = household();
});
afterAll(async () => {
  await browser?.close();
  await backend?.close();
});

/** Doubles the module's type, as a phone's large text setting does to a web view. */
async function largeText(): Promise<void> {
  await page.evaluate(() => {
    const root = [...document.querySelectorAll("#module, #module *")].find(
      (el) => el.shadowRoot,
    )!.shadowRoot!;
    // A constructed sheet: the host page's policy refuses an inline <style>.
    const sheet = new CSSStyleSheet();
    sheet.replaceSync(`:host, * { ${["body", "label", "meta", "title", "heading"]
      .map((role) => `--type-${role}: 400 30px/1.4 sans-serif !important;`)
      .join(" ")} }`);
    root.adoptedStyleSheets = [...root.adoptedStyleSheets, sheet];
  });
}

const details = () => page.getByRole("complementary", { name: "Details" });
const row = (name: string) =>
  details().getByRole("listitem").filter({ hasText: name });
const dialog = () => page.locator("dialog[open]");

/** Every control's box lies inside the viewport's width. */
async function fits(
  width: number,
  ...controls: ReturnType<typeof row>[]
): Promise<void> {
  for (const control of controls) {
    await control.scrollIntoViewIfNeeded();
    const box = (await control.boundingBox())!;
    expect(box.x).toBeGreaterThanOrEqual(0);
    expect(box.x + box.width).toBeLessThanOrEqual(width);
  }
}

describe("Stopping a Mac from Files inside Hub", () => {
  // FILES_PAIRINGS_SHOTS=<dir> renders the pictures in docs/general-modules.md.
  const shots = process.env["FILES_PAIRINGS_SHOTS"];
  it.runIf(shots)("renders the guide pictures", async () => {
    ({ page, posted, errors } = await openFilesHost(browser, backend, COMPACT));
    await page.getByRole("button", { name: /^(More|Details)$/ }).first().waitFor();
    await toolbar(page, "Details");
    await details().getByRole("button", { name: "Check desktop sync" }).click();
    await details().getByRole("button", { name: "Stop syncing Work Mac · DEF456" }).click();
    await dialog().screenshot({ path: `${shots}/files-stop-mac-confirm.png`, animations: "disabled" });
    await dialog().getByRole("button", { name: "Stop syncing", exact: true }).click();
    await row("Work Mac").getByText(/Stop requested/).waitFor();
    await page.screenshot({
      path: `${shots}/files-stop-mac-list.png`,
      animations: "disabled",
      clip: { x: 0, y: 0, width: COMPACT.width, height: 560 },
    });
  });

  it.each([
    ["compact", COMPACT],
    ["wide", WIDE],
  ])("hub_files_stop_without_handoff at %s size", async (_, size) => {
    ({ page, posted, errors } = await openFilesHost(browser, backend, size));
    await page
      .getByRole("button", { name: /^(More|Details)$/ })
      .first()
      .waitFor();
    await toolbar(page, "Details");
    await largeText();
    await details().getByRole("button", { name: "Check desktop sync" }).click();

    const stop = details().getByRole("button", {
      name: "Stop syncing Work Mac · DEF456",
    });
    await stop.waitFor();
    // The large type is in effect, so the boxes below prove that it still fits.
    expect(await stop.evaluate((button) => getComputedStyle(button).fontSize)).toBe("30px");
    await fits(size.width, row("Work Mac"), row("Home Mac"), stop);
    await stop.click();
    await dialog().waitFor();
    expect(await dialog().textContent()).toContain("Work Mac · DEF456");
    // Enter pressed once too often cancels.
    const cancel = dialog().getByRole("button", { name: "Cancel" });
    expect(await cancel.evaluate((button) => button.matches(":focus"))).toBe(
      true,
    );
    const confirm = dialog().getByRole("button", {
      name: "Stop syncing",
      exact: true,
    });
    await fits(size.width, cancel, confirm);
    await confirm.click();

    await row("Work Mac")
      .getByText(/Stop requested/)
      .waitFor();
    expect(current.world.stops).toEqual([WORK_MAC]);
    expect(await row("Home Mac").textContent()).not.toContain("Stop requested");
    // Focus lands on the Mac that was asked, not on the page.
    await expect.poll(() => row("Work Mac").evaluate((li) => li.matches(":focus"))).toBe(true);
    // The whole task stayed on the host page: no browser tab, no other module.
    expect(page.url()).toBe(`${backend.origin}/__host`);
    expect(page.context().pages()).toEqual([page]);
    expect(posted.filter((m) => ["objects.open", "openModule"].includes(m.method))).toEqual([]);

    // Access is taken away: the next refresh leaves no Mac on screen.
    current.world.denied = true;
    await details().getByRole("button", { name: "Check desktop sync" }).click();
    await details().getByText("Mac list unavailable.").waitFor();
    expect(await details().getByRole("listitem").count()).toBe(0);
    expect(errors).toEqual([]);
  });
});
