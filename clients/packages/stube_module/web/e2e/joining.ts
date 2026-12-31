import type { Browser, Page } from "playwright";

/** What the live tests that invite a person and join as them share. */
export interface Live {
  readonly origin: string;
  readonly cookies: Record<string, string>;
}

const DESK = { width: 1000, height: 620 };
const PHONE = { width: 390, height: 844 };

/** A phone-sized browser that asks for `locale` and confirms each passkey by itself. */
export const phoneWithPasskeys = async (browser: Browser, locale: string): Promise<Page> => {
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
export const openInvitations = async (
  browser: Browser,
  origin: string,
  cookies: Live["cookies"],
  { locale = "en-US", admin = "Admin", invitations = "Invitations" } = {},
): Promise<Page> => {
  const owner = await browser.newContext({ viewport: DESK, locale });
  // A `__Host-` cookie is accepted for an https address only; localhost gets it over http too.
  const url = origin.replace("http:", "https:");
  await owner.addCookies(Object.entries(cookies).map(([name, value]) => ({ name, value, url, secure: true })));
  const desk = await owner.newPage();
  await desk.goto(origin);
  await desk.getByRole("button", { name: admin }).first().click();
  await desk.getByRole("link", { name: invitations }).or(desk.getByRole("button", { name: invitations })).first().click();
  return desk;
};
