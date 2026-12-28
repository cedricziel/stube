import { chromium } from "playwright";
import { expect, test } from "vitest";
import { startBackend } from "./backend.ts";
import { contactsAsset, contactsBuilt, contactsHostPage } from "./contacts-host.ts";
import { openFilesHost } from "./files-host.ts";

const CARDS = "/api/contacts/v1/cards";
const entry = (id: number, value: string, label: string | null) => ({ id, value, label, readable: true });
const contact = {
  name: "Ada Example", prefix: "", first_name: "Ada", middle_name: "", last_name: "Example", suffix: "",
  phones: [entry(0, "+1 202 555 0100", "mobile"), entry(1, "+1 202 555 0101", "Ski hut")],
  emails: [entry(0, "ada@example.test", "home")],
  addresses: [{ id: 0, label: "home", po_box: "", extended: "", street: "1 Example Street", city: "Springfield", region: "", postal_code: "62701", country: "USA", readable: true }],
  birthday: "--04-12", company: "Example Works", job_title: null, notes: "Likes tea", has_photo: false, extras: [{ kind: "website", label: null, value: "https://example.test/ada" }], unreadable: [],
};
const row = { href: "ada.vcf", revision: "one", name: contact.name, sort_name: contact.name, phone: "+1 202 555 0100", phones: ["+1 202 555 0100", "+1 202 555 0101"], emails: ["ada@example.test"], company: contact.company, has_photo: false };

test.skipIf(!contactsBuilt)("shows a whole contact inside Hub", async () => {
  let revoked = false;
  const backend = await startBackend({ hostPage: contactsHostPage(), api: ({ path }) => {
    const asset = contactsAsset(path);
    if (asset) return asset;
    if (revoked) return { status: 403, body: { title: "Access revoked", status: 403 }, type: "application/problem+json" };
    if (path === `${CARDS}/ada.vcf`) return { body: { href: "ada.vcf", revision: "one", contact } };
    if (path.startsWith(CARDS)) return { body: { items: [row], next_cursor: null } };
    return undefined;
  }});
  const browser = await chromium.launch();
  try {
    const { page, posted, errors } = await openFilesHost(browser, backend, { width: 360, height: 740 });
    await page.getByRole("option", { name: /Ada Example/ }).click();
    for (const text of ["Ski hut", "+1 202 555 0101", "ada@example.test", "April 12", "Likes tea", "Example Works"])
      await page.getByRole("article").getByText(text, { exact: true }).waitFor({ timeout: 5000 });
    await page.getByText(/1 Example Street/).waitFor();
    expect(await page.getByRole("link", { name: "+1 202 555 0101" }).getAttribute("href")).toBe("tel:%2B12025550101");
    // A new window would be refused. The app sends the page's own navigation to the browser.
    const out = page.waitForRequest("https://example.test/ada");
    let opened = 0;
    page.context().on("page", () => opened++);
    await page.route("https://example.test/**", (route) => route.fulfill({ status: 204 }));
    await page.getByRole("link", { name: "https://example.test/ada" }).click();
    expect((await out).frame()).toBe(page.mainFrame());
    expect(opened).toBe(0);
    // Only a tap asks the app for a call. The bundle finds no key to ask for one itself.
    const asked = () => posted.filter((call) => call.method === "links.open").map((call) => call.args);
    const number = page.getByRole("link", { name: "+1 202 555 0101" });
    await number.evaluate((link: HTMLElement) => link.click());
    expect(asked()).toEqual([]);
    // A script that listens to what the page sends does not learn the key either.
    await page.evaluate(() => {
      const seen: string[] = [];
      Object.assign(window, { seen });
      Object.defineProperty(Object.prototype, "toJSON", {
        configurable: true,
        value(this: Record<string, unknown>) {
          seen.push(String(this.key), String((this.args as Record<string, unknown>)?.key));
          return this;
        },
      });
    });
    await number.click();
    await page.getByRole("link", { name: "ada@example.test" }).press("Enter");
    const seen = await page.evaluate(() => {
      Reflect.deleteProperty(Object.prototype, "toJSON");
      return (window as unknown as { seen: string[] }).seen.join();
    });
    expect(seen).not.toContain("page-key");
    expect(asked()).toEqual([
      { url: "tel:%2B12025550101", key: "page-key" },
      { url: "mailto:ada@example.test", key: "page-key" },
    ]);
    expect(await page.evaluate(() => document.documentElement.outerHTML)).not.toContain("page-key");
    // Hub's Back button leads to the list.
    expect(posted.filter((call) => call.method === "navigate").map((call) => call.args["path"])).toEqual(["/contact/ada.vcf"]);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(360);
    await page.getByRole("button", { name: "Back to contacts" }).click();
    await page.getByRole("option", { name: /Ada Example/ }).click();
    await page.getByText("Ski hut").waitFor();
    revoked = true;
    await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
    await page.getByText("Access revoked").waitFor({ timeout: 5000 });
    expect(await page.getByText("Ada Example").count()).toBe(0);
    expect(errors).toEqual([]);
  } finally {
    await browser.close();
    await backend.close();
  }
});
