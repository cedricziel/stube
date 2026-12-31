import { readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { afterAll, beforeAll, expect, it } from "vitest";
import { openInvitations, phoneWithPasskeys, type Live } from "./joining";

/**
 * Invites a person and joins as them on a real server, which checks the steps in the invitation
 * guides. A failure names the guides to update. Runs under `scripts/live-server.py`
 * with `STUBE_LIVE_HOST=localhost`, and is skipped without it. Set `GUIDE_SHOTS` to the
 * `docs/images` folder to save the pictures too, the German ones in `joining/de`.
 */
const file = process.env["STUBE_LIVE"];
const shots = process.env["GUIDE_SHOTS"];
const DESK = { width: 1000, height: 620 };

let browser: Browser;
beforeAll(async () => {
  if (file) browser = await chromium.launch();
});
afterAll(() => browser?.close());

const save = async (page: Page, name: string, fullPage = false): Promise<void> => {
  if (!shots) return;
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  await page.mouse.move(0, 0);
  await page.screenshot({ path: join(shots, "joining", name), animations: "disabled", fullPage });
};

it.skipIf(!file)("invite-someone.md and join-a-household.md: from the invitation to Stube", async () => {
  const { origin, cookies } = JSON.parse(readFileSync(file ?? "", "utf8")) as Live;

  const desk = await openInvitations(browser, origin, cookies);
  await desk.getByText("No pending invitations.").waitFor();
  await save(desk, "invitations.png");
  await desk.getByRole("button", { name: "Create link" }).click();
  const field = desk.getByLabel("Invitation link");
  const link = await field.inputValue();
  expect(link).toContain(`${origin}/invite/`);
  // The picture shows an example address.
  await field.evaluate((input: HTMLInputElement) => {
    input.value = "https://home.example.org/invite/example-only";
  });
  await save(desk, "invitation-link.png");

  const phone = await phoneWithPasskeys(browser, "en-US");
  await phone.goto(link);
  await phone.getByRole("heading", { name: "Join Example home" }).waitFor();
  await phone.getByLabel("Username").fill("mara");
  await phone.getByLabel("Your name").fill("Mara");
  await phone.getByLabel("Your name").blur();
  await save(phone, "join.png");
  await phone.getByRole("button", { name: "Create a passkey and join" }).click();
  await phone.getByRole("button", { name: "Show recovery codes" }).waitFor();
  await save(phone, "recovery-offer.png");
  await phone.getByRole("button", { name: "Show recovery codes" }).click();
  await phone.getByRole("link", { name: "I saved them" }).click();
  await phone.getByRole("heading", { name: "Continue as Mara" }).waitFor();
  await save(phone, "continue.png");
  await phone.getByRole("button", { name: /^(Continue|Allow)/ }).click();
  await phone.getByRole("heading", { name: /, Mara$/ }).waitFor();
  await phone.getByRole("button", { name: "Photos" }).waitFor();
  await save(phone, "apps-phone.png");

  await desk.getByRole("button", { name: "Done" }).click();
  await desk.getByRole("link", { name: "Members" }).or(desk.getByRole("button", { name: "Members" })).first().click();
  await desk.getByText("Mara").first().waitFor();
  await save(desk, "members.png");
});

it.skipIf(!file)("de/invite-someone.md and de/join-a-household.md: from the invitation to Stube", async () => {
  const { origin, cookies } = JSON.parse(readFileSync(file ?? "", "utf8")) as Live;
  const german = { locale: "de-AT", admin: "Verwaltung", invitations: "Einladungen" };
  const desk = await openInvitations(browser, origin, cookies, german);
  await desk.getByText("Keine offenen Einladungen.").waitFor();
  await save(desk, "de/invitations.png");
  await desk.getByRole("button", { name: "Link erstellen" }).click();
  const field = desk.getByLabel("Einladungslink");
  const link = await field.inputValue();
  await field.evaluate((input: HTMLInputElement) => {
    input.value = "https://home.example.org/invite/example-only";
  });
  await save(desk, "de/invitation-link.png");

  const phone = await phoneWithPasskeys(browser, "de-AT");
  await phone.goto(link);
  await phone.getByRole("heading", { name: "Example home beitreten" }).waitFor();
  expect(await phone.locator("html").getAttribute("lang")).toBe("de");
  await phone.getByLabel("Benutzername").fill("jonas");
  await phone.getByLabel("Dein Name").fill("Jonas");
  await phone.getByLabel("Dein Name").blur();
  // The steps come first on this page. The picture ends below the passkey button, above the key.
  await phone
    .getByRole("button", { name: "Passkey erstellen und beitreten" })
    .evaluate((button) => window.scrollBy(0, button.getBoundingClientRect().bottom + 24 - window.innerHeight));
  await save(phone, "de/join.png");
  await phone.getByRole("button", { name: "Passkey erstellen und beitreten" }).click();
  await phone.getByRole("button", { name: "Wiederherstellungscodes zeigen" }).waitFor();
  await save(phone, "de/recovery-offer.png");
  await phone.getByRole("button", { name: "Wiederherstellungscodes zeigen" }).click();
  await phone.getByRole("heading", { name: "Sichere diese Wiederherstellungscodes" }).waitFor();
  await phone.getByRole("link", { name: "Ich habe sie gesichert" }).click();
  await phone.getByRole("heading", { name: "Weiter als Jonas" }).waitFor();
  await save(phone, "de/continue.png");
  await phone.getByRole("button", { name: "Weiter", exact: true }).click();
  await phone.getByRole("heading", { name: /, Jonas$/ }).waitFor();
  await phone.getByRole("button", { name: "Fotos" }).waitFor();
  await save(phone, "de/apps-phone.png");

  await desk.getByRole("button", { name: "Fertig" }).click();
  await desk.getByRole("link", { name: "Mitglieder" }).or(desk.getByRole("button", { name: "Mitglieder" })).first().click();
  await desk.getByText("Jonas").first().waitFor();
  await save(desk, "de/members.png");
});
