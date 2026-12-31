import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { afterAll, beforeAll, expect, it, onTestFailed } from "vitest";

/**
 * Follows `docs/notes-in-and-out.md` on the desktop of a real server with a made-up export: into
 * Files, into Notes and out as a ZIP. A failure names the guide to update. Runs under
 * `scripts/live-server.py` with `STUBE_LIVE_HOST=localhost`, and is skipped without it. Set
 * `GUIDE_SHOTS` to the `docs/images` folder to save the pictures too.
 */
interface Live {
  readonly origin: string;
  readonly cookies: Record<string, string>;
}
const file = process.env["STUBE_LIVE"];
const shots = process.env["GUIDE_SHOTS"];

/** A picture of one colour: 1 x 1, as a PNG. */
const DOT = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
  "base64",
);
/** Each file of the export with the day it was last changed. */
const EXPORT: readonly (readonly [string, string | Buffer, string])[] = [
  ["Start here.md", "# Start here\n\nThe [sweet rolls](Recipes/Süße%20Brötchen.md) and [[Lake]].\n", "2011-05-01T10:01:01Z"],
  ["Recipes/Süße Brötchen.md", "# Süße Brötchen\n\nFlour, milk and sugar. #baking\n", "2012-06-01T10:00:03Z"],
  ["Trips/2011/Lake.md", "# Lake\n\n![The map](Map%20of%20the%20lake.png)\n", "2011-07-02T08:30:05Z"],
  ["Trips/2011/Map of the lake.png", DOT, "2011-07-02T08:31:07Z"],
  [".settings/app.json", '{"theme": "dark"}', "2013-01-01T00:00:01Z"],
];

let browser: Browser;
let work: string;
beforeAll(async () => {
  if (!file) return;
  work = mkdtempSync(join(tmpdir(), "stube-notes-"));
  browser = await chromium.launch();
});
afterAll(async () => {
  if (!file) return;
  await browser.close();
  rmSync(work, { recursive: true, force: true });
});

/** Every file below `root`: its path, bytes and the second it was last changed. */
const filesIn = (root: string): unknown[] =>
  readdirSync(root, { recursive: true, encoding: "utf8" })
    .filter((path) => statSync(join(root, path)).isFile())
    .sort()
    .map((path) => [path, readFileSync(join(root, path)).toString("base64"), Math.floor(statSync(join(root, path)).mtimeMs / 1000)]);

const save = async (page: Page, name: string): Promise<void> => {
  if (!shots) return;
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  await page.mouse.move(0, 0);
  await page.screenshot({ path: join(shots, "notes", name), animations: "disabled" });
};

/** Prints what `page` asked, got and logged, and what it shows, when the test fails. */
const traced = (page: Page): void => {
  const start = Date.now();
  const lines: string[] = [];
  const note = (line: string): void => void lines.push(`${String(Date.now() - start).padStart(6)} ms ${line}`);
  page.on("request", (request) => { note(`> ${request.method()} ${request.url()}`); });
  page.on("response", (response) => { note(`< ${String(response.status())} ${response.url()}`); });
  page.on("requestfailed", (request) => { note(`! ${request.failure()?.errorText ?? ""} ${request.url()}`); });
  page.on("console", (message) => { note(`${message.type()}: ${message.text()}`); });
  page.on("pageerror", (error) => { note(`uncaught: ${String(error)}`); });
  onTestFailed(async () => {
    note(`the test failed at ${page.url()}`);
    const shown = await page.locator("body").ariaSnapshot({ timeout: 5000 }).catch(String);
    console.error(`${lines.join("\n")}\n\n${shown}`);
  });
};

it.skipIf(!file)("notes-in-and-out.md: into Files, into Notes and out as a ZIP", async () => {
  const { origin, cookies } = JSON.parse(readFileSync(file ?? "", "utf8")) as Live;
  const exported = join(work, "My notes");
  for (const [path, content, day] of EXPORT) {
    mkdirSync(dirname(join(exported, path)), { recursive: true });
    writeFileSync(join(exported, path), content);
    utimesSync(join(exported, path), new Date(day), new Date(day));
  }

  const context = await browser.newContext({ viewport: { width: 1100, height: 700 }, acceptDownloads: true });
  // A `__Host-` cookie is accepted for an https address only; localhost gets it over http too.
  const url = origin.replace("http:", "https:");
  await context.addCookies(Object.entries(cookies).map(([name, value]) => ({ name, value, url, secure: true })));
  const page = await context.newPage();
  traced(page);

  // Bring your notes in.
  await page.goto(`${origin}/app/files`);
  await page.getByRole("button", { name: "Upload", exact: true }).click();
  const choosing = page.waitForEvent("filechooser");
  await page.getByRole("menuitem", { name: "Upload folder" }).click();
  await (await choosing).setFiles(exported);
  const row = page.getByRole("row", { name: /My notes/ }).or(page.getByRole("option", { name: /My notes/ })).first();
  await row.waitFor();
  await row.dblclick();
  await page.getByText("Start here.md").first().waitFor();
  const folder = decodeURIComponent(page.url());
  await save(page, "in-files.png");

  // Use the folder as a notebook.
  await page.goto(`${origin}/app/notes`);
  await page.getByRole("button", { name: "Notes", exact: true }).last().click();
  await page.getByRole("menuitem", { name: "Use a folder as notebook…" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByText("My notes").first().click();
  await expect.poll(() => dialog.getByRole("button", { name: "Use this folder" }).isEnabled()).toBe(true);
  await dialog.getByText("Recipes").waitFor();
  await save(page, "use-folder.png");
  await dialog.getByRole("button", { name: "Use this folder" }).click();
  await page.getByRole("treeitem", { name: "Start here" }).click();
  expect(await page.getByRole("tree").innerText()).not.toContain("settings");

  // Its links and pictures work.
  const text = page.getByRole("textbox", { name: "Text of Start here" });
  await text.getByText("sweet rolls").click();
  await page.getByRole("button", { name: "Open Süße Brötchen" }).click();
  await page.getByRole("textbox", { name: "Text of Süße Brötchen" }).waitFor();
  await page.getByRole("treeitem", { name: "Start here" }).click();
  await text.getByText("Lake").click();
  await page.getByRole("button", { name: "Open Lake" }).click();
  await page.getByRole("img", { name: "The map" }).waitFor();

  // Take your notes out.
  await page.goto(folder);
  await page.getByText("Start here.md").first().waitFor();
  const details = page.getByRole("button", { name: "Details" });
  if ((await details.getAttribute("aria-pressed")) !== "true") await details.click();
  const zip = page.getByRole("button", { name: "Download ZIP" });
  await zip.waitFor();
  await save(page, "download-zip.png");
  const downloading = page.waitForEvent("download");
  await zip.click();
  const download = await downloading;
  expect(download.suggestedFilename()).toBe("My notes.zip");
  const archive = join(work, "out.zip");
  await download.saveAs(archive);
  const out = join(work, "out");
  execFileSync("unzip", ["-q", archive, "-d", out]);
  expect(filesIn(out)).toEqual(filesIn(exported));
}, 120_000);
