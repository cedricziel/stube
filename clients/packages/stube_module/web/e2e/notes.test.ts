import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { type Api, type Backend, startBackend } from "./backend.ts";
import { filesHostPage, openFilesHost, type Posted } from "./files-host.ts";
import { noteStore } from "./note-store.ts";

/**
 * Notes with the real bundle in the page Hub loads it in, on a phone. Set `GUIDE_SHOTS` to the
 * `docs/images` folder to save the picture of the guide too.
 */
const shots = process.env["GUIDE_SHOTS"];
const TEXT = `Sow after the last frost.

- [x] Order beans
- [ ] Build the frame

Ask **Sam** for the long ladder.
`;
const uuid = (n: number): string => `0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`;
const BOOK = `stube:files:folder:${uuid(1)}`;
const NOTE = `stube:files:file:${uuid(2)}`;
const LIST = "/api/files/v1/notebooks";
const api: Api = ({ path }) => {
  const { pathname } = new URL(path, "http://stube.test");
  if (pathname === LIST) return { body: { items: [{ id: BOOK, name: "Notes", own: true, shared: false, can_edit: true }] } };
  if (pathname === `${LIST}/${uuid(1)}/notes`) {
    const items = [{ id: NOTE, name: "Garden.md", parent: BOOK, kind: "file", modified_at: "2026-12-01T10:00:00Z" }];
    return { headers: { etag: '"1"' }, body: { items, next_cursor: null } };
  }
  if (pathname === `/api/files/v1/files/${uuid(2)}/content`)
    return { type: "text/markdown", headers: { etag: '"v1"' }, body: TEXT };
  if (pathname === "/api/v1/authz/check") return { body: { allowed: true } };
  return pathname.startsWith("/api/") ? { body: { items: [], next_cursor: null, state: "s1" } } : undefined;
};

let browser: Browser;
let backend: Backend;
let page: Page;
let posted: Posted[];
let errors: string[];

beforeAll(async () => {
  backend = await startBackend({ hostPage: filesHostPage({ app: "notes" }), api });
  browser = await chromium.launch();
  ({ page, posted, errors } = await openFilesHost(browser, backend, { width: 390, height: 760, hasTouch: true }));
});
afterAll(async () => {
  await browser?.close();
  await backend?.close();
});

/** Where the app is: the steps the page asked for, which Back takes away one by one. */
const steps = (): string[] => {
  const all = ["/"];
  for (const { method, args } of posted) {
    if (method !== "navigate") continue;
    if (args["replace"] === true) all.pop();
    all.push(args["path"] as string);
  }
  return all;
};
const go = (path: string) => page.evaluate((to) => (window as any).__stubeBridgePush("route", { path: to }), path);

describe("Notes in Hub", () => {
  it("back_goes_from_the_note_to_the_list", async () => {
    const row = page.getByRole("treeitem", { name: "Garden" });
    await row.tap();
    await page.getByText(/last frost/).waitFor();
    expect(await row.isVisible()).toBe(false);
    if (shots) await page.screenshot({ path: join(shots, "notes/hub.png") });

    const [before, at] = steps().slice(-2);
    expect(at).toContain(uuid(2));
    await go(before!);
    await row.waitFor();
    expect(await page.getByText(/last frost/).isVisible()).toBe(false);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    expect(errors).toEqual([]);
  });

  it("a_tick_is_saved_in_the_note", async () => {
    const stored = await noteStore(page, uuid(2), TEXT);
    await page.getByRole("treeitem", { name: "Garden" }).tap();
    const frame = page.getByRole("checkbox", { name: "Build the frame" });
    await frame.tap();
    expect(await frame.isChecked()).toBe(true);
    if (shots) await page.screenshot({ path: join(shots, "notes/ticked.png") });
    // Leaving does not lose it.
    await go(steps().findLast((path) => !path.includes(uuid(2)))!);
    await page.getByRole("treeitem", { name: "Garden" }).waitFor();
    await expect.poll(() => stored.text).toBe(TEXT.replace("[ ] Build", "[x] Build"));
    expect(stored.saves).toBe(1);
    expect(errors).toEqual([]);
  });

  it("a_finger_ticks_the_box_it_is_on", async () => {
    await page.getByRole("treeitem", { name: "Garden" }).tap();
    expect(await page.evaluate(() => matchMedia("(pointer: coarse)").matches)).toBe(true);
    const beans = page.getByRole("checkbox", { name: "Order beans" });
    const frame = page.getByRole("checkbox", { name: "Build the frame" });
    const [upper, lower] = [(await beans.boundingBox())!, (await frame.boundingBox())!];
    const middle = (box: typeof upper) => box.y + box.height / 2;
    expect(middle(lower) - middle(upper)).toBeGreaterThanOrEqual(44);
    const [before, was] = [await beans.isChecked(), await frame.isChecked()];
    // A little inside each side of the line between the two rows.
    const between = (middle(upper) + middle(lower)) / 2;
    const x = upper.x + upper.width / 2;
    await page.touchscreen.tap(x, between - 4);
    expect([await beans.isChecked(), await frame.isChecked()]).toEqual([!before, was]);
    await page.touchscreen.tap(x, between + 4);
    expect([await beans.isChecked(), await frame.isChecked()]).toEqual([!before, !was]);
    // Beside the box a tap puts the cursor there, and brings the bar above the keyboard.
    await page.getByText("Order beans").tap();
    expect([await beans.isChecked(), await frame.isChecked()]).toEqual([!before, !was]);
    const bold = page.getByRole("toolbar", { name: "Format" }).getByRole("button", { name: "Bold" });
    expect((await bold.boundingBox())!.height).toBeGreaterThanOrEqual(44);
    await go(steps().findLast((path) => !path.includes(uuid(2)))!);
    await page.getByRole("treeitem", { name: "Garden" }).waitFor();
  });

  it("the_keyboard_leaves_the_text_in_view", async () => {
    await page.getByRole("treeitem", { name: "Garden" }).tap();
    // A keyboard on a phone takes the lower part of the page away.
    await page.setViewportSize({ width: 390, height: 420 });
    const text = page.getByRole("textbox", { name: "Text of Garden" });
    await text.tap();
    await page.keyboard.press("Control+End");
    await page.keyboard.type("Last words");
    const box = (await text.getByText("Last words").boundingBox())!;
    expect(box.y).toBeGreaterThan(0);
    expect(box.y + box.height).toBeLessThanOrEqual(420);
  });

  it("a_chosen_picture_comes_into_the_note", async () => {
    await page.setViewportSize({ width: 390, height: 760 });
    await go(steps().findLast((path) => !path.includes(uuid(2)))!);
    await page.getByRole("treeitem", { name: "Garden" }).waitFor();
    const stored = await noteStore(page, uuid(2), TEXT);
    const map = await page.screenshot({ clip: { x: 0, y: 0, width: 60, height: 40 } });
    const made: string[] = [];
    await page.route("**/api/files/v1/files", (route) => {
      const { name, parent } = route.request().postDataJSON() as { name: string; parent: string };
      made.push(name);
      return route.fulfill({ status: 201, json: { id: `stube:files:file:${uuid(9)}`, kind: "file", name, parent } });
    });
    await page.route(`**/files/${uuid(9)}/content*`, (route) => route.fulfill({ body: map, contentType: "image/png" }));
    await page.getByRole("treeitem", { name: "Garden" }).tap();
    await page.getByText("last frost").tap();
    const button = page.getByRole("toolbar", { name: "Format" }).getByRole("button", { name: "Picture" });
    expect((await button.boundingBox())!.height).toBeGreaterThanOrEqual(44);
    const [chooser] = await Promise.all([page.waitForEvent("filechooser"), button.tap()]);
    expect(chooser.isMultiple()).toBe(true);
    await chooser.setFiles({ name: "Beds.png", mimeType: "image/png", buffer: map });
    await page.getByRole("img", { name: "Beds.png" }).waitFor();
    await page.keyboard.press("Control+s");
    await expect.poll(() => stored.text).toContain("![[Beds.png]]");
    expect(made).toEqual(["Beds.png"]);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    expect(errors).toEqual([]);
  });

  it("a_deleted_note_comes_back_in_hub", async () => {
    await go(steps().findLast((path) => !path.includes(uuid(2)))!);
    const row = page.getByRole("treeitem", { name: "Garden" });
    await row.waitFor();
    const asked: string[] = [];
    let there = true;
    await page.route(`**${LIST}/${uuid(1)}/notes*`, (route) =>
      there
        ? route.fallback()
        : route.fulfill({ headers: { etag: '"2"' }, json: { items: [], next_cursor: null } }),
    );
    await page.route(`**/api/files/v1/nodes/${uuid(2)}`, (route) => {
      if (route.request().method() !== "DELETE") return route.fallback();
      asked.push("delete");
      there = false;
      return route.fulfill({ status: 204 });
    });
    await page.route(`**/api/files/v1/trash/${uuid(2)}/restore`, (route) => {
      asked.push("restore");
      there = true;
      return route.fulfill({ json: { id: NOTE, kind: "file", name: "Garden.md", parent: BOOK } });
    });
    await row.tap();
    await page.getByRole("button", { name: "More" }).tap();
    await page.getByRole("menuitem", { name: "Delete" }).tap();
    const undo = page.getByRole("button", { name: "Undo" });
    await undo.waitFor();
    await row.waitFor({ state: "detached" });
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    const box = (await undo.boundingBox())!;
    expect(box.y + box.height).toBeLessThanOrEqual(760);
    await undo.tap();
    await page.getByText(/last frost/).waitFor();
    expect(asked).toEqual(["delete", "restore"]);
    expect(errors).toEqual([]);
  });

  it("a_note_moves_in_hub", async () => {
    await go(steps().findLast((path) => !path.includes(uuid(2)))!);
    const row = page.getByRole("treeitem", { name: "Garden" });
    await row.waitFor();
    const [trips, stamp] = [`stube:files:folder:${uuid(7)}`, "2026-12-02T10:00:00Z"];
    let parent = BOOK;
    const bodies: unknown[] = [];
    await page.route(`**${LIST}/${uuid(1)}/notes*`, (route) =>
      route.fulfill({
        headers: { etag: `"${parent}"` },
        json: {
          items: [
            { id: trips, kind: "folder", name: "Trips", parent: BOOK, modified_at: stamp },
            { id: NOTE, kind: "file", name: "Garden.md", parent, modified_at: stamp },
          ],
          next_cursor: null,
        },
      }),
    );
    await page.route(`**/api/files/v1/files/${uuid(2)}/note-move`, (route) => {
      const body = route.request().postDataJSON() as { parent: string; dry_run?: boolean };
      if (!body.dry_run) {
        parent = body.parent;
        bodies.push(body);
      }
      return route.fulfill({
        json: {
          id: NOTE,
          parent: body.parent,
          changed: 1,
          not_changed: 0,
          kept: [],
          changes: body.dry_run ? [] : [{ id: NOTE, version: 7 }],
          links_checked: true,
          too_many_links: false,
        },
      });
    });
    // Back in view, the page looks for changes and finds the folder.
    await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
    await page.getByRole("treeitem", { name: "Trips" }).waitFor();
    await row.tap();
    await page.getByRole("button", { name: "More" }).tap();
    await page.getByRole("menuitem", { name: "Move" }).tap();
    await page.getByRole("combobox", { name: "Folder" }).tap();
    await page.getByRole("option", { name: "Trips" }).tap();
    await page.getByText("Links in 1 note will change, so that they still work.").waitFor();
    await page.getByRole("button", { name: "Move", exact: true }).tap();
    const undo = page.getByRole("button", { name: "Undo" });
    await undo.waitFor();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await undo.tap();
    await undo.waitFor({ state: "detached" });
    expect(bodies).toEqual([{ parent: trips }, { parent: BOOK, undo: [{ id: NOTE, version: 7 }] }]);
    expect(errors).toEqual([]);
  });

  it("an_earlier_version_comes_back_in_hub", async () => {
    await go(steps().findLast((path) => !path.includes(uuid(2)))!);
    const row = page.getByRole("treeitem", { name: "Garden" });
    await row.waitFor();
    const stored = await noteStore(page, uuid(2), TEXT);
    let etag = '"v1"';
    const asked: (string | undefined)[] = [];
    await page.route(`**/api/files/v1/files/${uuid(2)}/versions**`, (route) => {
      if (route.request().method() === "POST") {
        asked.push(route.request().headers()["if-match"]);
        stored.text = "Sow in March.\n";
        etag = '"v2"';
      } else if (route.request().url().endsWith("/versions/1/text"))
        return route.fulfill({ json: { version: 1, text: "Sow in **March**.\n" } });
      return route.fulfill({
        json: {
          content_etag: etag,
          keeps_all: true,
          previous: null,
          current: { size: 90, saved_at: "2026-12-02T10:00:00Z" },
          items: [{ version: 1, size: 15, saved_at: "2026-12-01T10:00:00Z", replaced_at: "2026-12-02T10:00:00Z" }],
          next_cursor: null,
        },
      });
    });
    await row.tap();
    await page.getByRole("button", { name: "More" }).tap();
    await page.getByRole("menuitem", { name: "Versions" }).tap();
    await page.getByRole("button", { name: /^Show: Saved Dec 1/ }).tap();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    await page.getByRole("region", { name: "Text of this version" }).getByText("March", { exact: true }).waitFor();
    await page.getByRole("dialog", { name: /^Saved Dec 1/ }).getByRole("button", { name: "Restore" }).tap();
    await page.getByText("Version restored.").waitFor();
    await page.getByRole("button", { name: "Close" }).tap();
    expect(asked).toEqual(['"v1"']);
    expect(errors).toEqual([]);
  });
});
