import { readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { afterAll, beforeAll, expect, it } from "vitest";
import { openInvitations, phoneWithPasskeys, type Live } from "./joining";

/**
 * The proof of the `interface-language` change on a real server: a person with a German browser
 * joins, finds Stube and Settings in German with "du", chooses "Sie" and then English. Runs under
 * `scripts/live-server.py` with `STUBE_LIVE_HOST=localhost`, and is skipped without it. Set
 * `GUIDE_SHOTS` to the `docs/images` folder to save the pictures of the joining guides.
 */
const file = process.env["STUBE_LIVE"];
const shots = process.env["GUIDE_SHOTS"];

let browser: Browser;
beforeAll(async () => {
  if (file) browser = await chromium.launch();
});
afterAll(() => browser?.close());

it.skipIf(!file)("a German browser gets du, then Sie, then English, as chosen", async () => {
  const { origin, cookies } = JSON.parse(readFileSync(file ?? "", "utf8")) as Live;
  const desk = await openInvitations(browser, origin, cookies);
  await desk.getByRole("button", { name: "Create link" }).click();
  const link = await desk.getByLabel("Invitation link").inputValue();
  const page = await phoneWithPasskeys(browser, "de-DE");
  const save = async (name: string): Promise<void> => {
    if (!shots) return;
    await page.evaluate(() => document.fonts.ready.then(() => undefined));
    await page.mouse.move(0, 0);
    await page.screenshot({ path: join(shots, "joining", name), animations: "disabled" });
  };

  await page.goto(link);
  await page.getByLabel("Benutzername").fill("jonas");
  await page.getByLabel("Dein Name").fill("Jonas");
  await page.getByRole("button", { name: "Passkey erstellen und beitreten" }).click();
  await page.getByRole("button", { name: "Wiederherstellungscodes zeigen" }).click();
  await page.getByRole("link", { name: "Ich habe sie gesichert" }).click();
  await page.getByRole("button", { name: "Weiter", exact: true }).click();
  await page.getByRole("heading", { name: /^Guten (Morgen|Tag|Abend), Jonas$/ }).waitFor();

  /** Goes to the start page by the bar at the bottom, checks its greeting and opens Settings → Language. */
  const visit = async (start: string, greeting: RegExp, settings: string, section: string): Promise<void> => {
    await page.getByRole("button", { name: start, exact: true }).click();
    await page.getByRole("heading", { name: greeting }).waitFor();
    await page.getByRole("button", { name: settings, exact: true }).first().click();
    const item = page.getByRole("link", { name: section }).or(page.getByRole("button", { name: section }));
    const radio = page.getByRole("radio", { name: "English" });
    // Settings opens on its list of sections, or where it was left.
    await item.first().or(radio).waitFor();
    if (!(await radio.isVisible())) await item.first().click();
    await radio.waitFor();
  };
  const choose = async (language: string, button: string): Promise<void> => {
    await page.getByRole("radio", { name: language }).check();
    const loaded = page.waitForEvent("load");
    await page.getByRole("button", { name: button }).click();
    await loaded;
  };

  const german = /^Guten (Morgen|Tag|Abend), Jonas$/;
  await visit("Start", german, "Einstellungen", "Sprache");
  await page.getByText("In dieser Sprache siehst du Stube im Web.").waitFor();
  await save("de/language.png");

  await choose("Deutsch (Sie)", "Speichern");
  await visit("Start", german, "Einstellungen", "Sprache");
  await page.getByText("In dieser Sprache sehen Sie Stube im Web.").waitFor();

  await choose("English", "Speichern");
  await visit("Home", /^Good (morning|afternoon|evening), Jonas$/, "Settings", "Language");
  await page.getByText("The language Stube uses for you on the web.").waitFor();
  await save("language.png");
  expect(await page.locator("html").getAttribute("lang")).toBe("en");
});
