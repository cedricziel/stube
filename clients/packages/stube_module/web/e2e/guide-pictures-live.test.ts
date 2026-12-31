import { readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { afterAll, beforeAll, expect, it } from "vitest";

/**
 * Invites a person and joins as them on a real server, which checks the steps in the invitation
 * guides. A failure names the guides to update. Runs under `scripts/live-server.py`
 * with `STUBE_LIVE_HOST=localhost`, and is skipped without it. Set `GUIDE_SHOTS` to the
 * `docs/images` folder to save the pictures too, the German ones in `joining/de`.
 */
interface Live {
  readonly origin: string;
  readonly cookies: Record<string, string>;
}
const file = process.env["STUBE_LIVE"];
const shots = process.env["GUIDE_SHOTS"];
const DESK = { width: 1000, height: 620 };
const PHONE = { width: 390, height: 844 };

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

/** A phone-sized browser that asks for `locale` and confirms each passkey by itself. */
const phoneWithPasskeys = async (locale: string): Promise<Page> => {
  const guest = await browser.newContext({ viewport: PHONE, hasTouch: true, locale });
  const phone = await guest.newPage();
  const cdp = await guest.newCDPSession(phone);
  await cdp.send("WebAuthn.enable");
  await cdp.send("WebAuthn.addVirtualAuthenticator", {
    options: {
      protocol: "ctap2",
      transport: "internal",
      hasResidentKey: true,
      hasUserVerification: true,
      isUserVerified: true,
      automaticPresenceSimulation: true,
    },
  });
  return phone;
};

/** The owner's Invitations page in Admin. */
const openInvitations = async (origin: string, cookies: Live["cookies"]): Promise<Page> => {
  const owner = await browser.newContext({ viewport: DESK });
  // A `__Host-` cookie is accepted for an https address only; localhost gets it over http too.
  const url = origin.replace("http:", "https:");
  await owner.addCookies(Object.entries(cookies).map(([name, value]) => ({ name, value, url, secure: true })));
  const desk = await owner.newPage();
  await desk.goto(origin);
  await desk.getByRole("button", { name: "Admin" }).first().click();
  await desk.getByRole("link", { name: "Invitations" }).or(desk.getByRole("button", { name: "Invitations" })).first().click();
  return desk;
};

it.skipIf(!file)("invite-someone.md and join-a-household.md: from the invitation to Stube", async () => {
  const { origin, cookies } = JSON.parse(readFileSync(file ?? "", "utf8")) as Live;

  const desk = await openInvitations(origin, cookies);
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

  const phone = await phoneWithPasskeys("en-US");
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

it.skipIf(!file)("de/join-a-household.md: a person with a German phone joins in German", async () => {
  const { origin, cookies } = JSON.parse(readFileSync(file ?? "", "utf8")) as Live;
  const desk = await openInvitations(origin, cookies);
  await desk.getByRole("button", { name: "Create link" }).click();
  const link = await desk.getByLabel("Invitation link").inputValue();

  const phone = await phoneWithPasskeys("de-AT");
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
});
