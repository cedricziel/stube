import { mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright";
import { expect, test } from "vitest";
import { SHELL_DIST, startBackend } from "./backend.ts";
import {
  contactsAsset,
  contactsBuilt,
  contactsHostPage,
} from "./contacts-host.ts";
import { openFilesHost } from "./files-host.ts";
import { hostScript, renderHostPage } from "./render-host-page.ts";

const CARDS = "/api/contacts/v1/cards";
/** Every request names the address book in its query. */
const bare = (path: string) => path.split("?", 1)[0] ?? "";
const shared = "stube:contacts:book:0000";
const books = { body: { items: [{ id: shared, kind: "shared", seen_by: "household", can_change: true }] } };
const entry = (id: number, value: string, label: string | null) => ({ id, value, label, readable: true });
const contact = {
  name: "Ada Example", prefix: "", first_name: "Ada", middle_name: "", last_name: "Example", suffix: "",
  phones: [entry(0, "+1 202 555 0100", "mobile"), entry(1, "+1 202 555 0101", "Ski hut")],
  emails: [entry(0, "ada@example.test", "home")],
  addresses: [{ id: 0, label: "home", po_box: "", extended: "", street: "1 Example Street", city: "Springfield", region: "", postal_code: "62701", country: "USA", readable: true }],
  birthday: "--04-12", company: "Example Works", job_title: null, notes: "Likes tea", has_photo: false, extras: [{ kind: "website", label: null, value: "https://example.test/ada" }], unreadable: [],
};
const row = { book: shared, href: "ada.vcf", revision: "one", name: contact.name, sort_name: contact.name, phone: "+1 202 555 0100", phones: ["+1 202 555 0100", "+1 202 555 0101"], emails: ["ada@example.test"], company: contact.company, has_photo: false };

test.skipIf(!contactsBuilt)("shows a whole contact inside Hub", async () => {
  let revoked = false;
  const backend = await startBackend({ hostPage: contactsHostPage(), api: ({ path }) => {
    const asset = contactsAsset(path);
    if (asset) return asset;
    if (revoked) return { status: 403, body: { title: "Access revoked", status: 403 }, type: "application/problem+json" };
    if (path.endsWith("/books")) return books;
    if (bare(path) === `${CARDS}/ada.vcf`) return { body: { book: shared, href: "ada.vcf", revision: "one", contact } };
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
    expect(posted.filter((call) => call.method === "navigate").map((call) => call.args["path"])).toEqual(["/contact/0000/ada.vcf"]);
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

test.skipIf(!contactsBuilt)("corrects an address and chooses a photo inside Hub", async () => {
  const sent: { body: unknown; match: string | undefined; key: string | undefined }[] = [];
  const [address] = contact.addresses;
  let now = { book: shared, href: "ada.vcf", revision: "one", contact };
  let away = true;
  const backend = await startBackend({ hostPage: contactsHostPage(), api: ({ path, method, body, headers }) => {
    const asset = contactsAsset(path);
    if (asset) return asset;
    if (path.endsWith("/books")) return books;
    if (bare(path) !== `${CARDS}/ada.vcf`) return path.startsWith(CARDS) ? { body: { items: [row], next_cursor: null } } : undefined;
    if (method !== "PATCH") return { body: now };
    sent.push({ body: JSON.parse(body), match: headers["if-match"], key: headers["idempotency-key"]?.toString() });
    if (away) return { status: 503, body: { title: "Try again later", status: 503 }, type: "application/problem+json" };
    now = { ...now, revision: "two", contact: { ...contact, addresses: address ? [{ ...address, city: "Shelbyville" }] : [] } };
    return { body: now };
  }});
  const browser = await chromium.launch();
  try {
    const { page, posted, errors } = await openFilesHost(browser, backend, { width: 360, height: 740 });
    await page.getByRole("option", { name: /Ada Example/ }).click();
    await page.getByRole("button", { name: "Edit" }).click();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(360);
    await page.getByRole("group", { name: "Address 1" }).getByLabel("City").fill("Shelbyville");
    // Any picture will do.
    await page.getByLabel("Photo file").setInputFiles({ name: "me.png", mimeType: "image/png", buffer: await page.screenshot() });
    await page.getByRole("form").locator("img[src^='data:image/jpeg']").waitFor({ timeout: 5000 });
    expect(await page.locator("form img").evaluate((img: HTMLImageElement) => img.decode().then(() => img.naturalHeight))).toBe(512);
    await page.getByRole("button", { name: "Save" }).click();
    const again = page.getByRole("button", { name: "Try again" });
    await again.waitFor({ timeout: 5000 });
    away = false;
    await again.click();
    await page.getByRole("article").getByText(/Shelbyville/).waitFor({ timeout: 5000 });
    expect(sent.at(-1)).toMatchObject({ match: '"one"', body: { addresses: [{ id: 0, city: "Shelbyville" }], photo: expect.stringMatching(/^\/9j\//) } });
    expect(new Set(sent.map(({ key }) => key)).size).toBe(1);
    // Hub's Back button leads from the contact to the list, not into the form.
    const moves = posted.filter((call) => call.method === "navigate").map((call) => [call.args["path"], call.args["replace"] ?? false]);
    expect(moves).toEqual([["/contact/0000/ada.vcf", false], ["/contact/0000/ada.vcf/edit", false], ["/contact/0000/ada.vcf", true]]);
    expect(errors.filter((error) => !error.includes("503"))).toEqual([]);
  } finally {
    await browser.close();
    await backend.close();
  }
});

const own = "stube:contacts:book:1111";
const both = { body: { items: [{ id: shared, kind: "shared", seen_by: "household", can_change: true }, { id: own, kind: "private", seen_by: "you", can_change: true }] } };

test.skipIf(!contactsBuilt)("moves a contact to the private book inside Hub", async () => {
  let now = { book: shared, href: "ada.vcf", revision: "one", contact };
  const moves: { path: string; body: unknown }[] = [];
  const backend = await startBackend({ hostPage: contactsHostPage(), api: ({ path, body }) => {
    const asset = contactsAsset(path);
    if (asset) return asset;
    if (path.endsWith("/books")) return both;
    if (bare(path).endsWith("/move")) {
      moves.push({ path, body: JSON.parse(body) });
      now = { ...now, book: own, href: "new.vcf", revision: "two" };
      return { body: { book: now.book, href: now.href, revision: now.revision } };
    }
    if (bare(path) === `${CARDS}/${now.href}`) return { body: now };
    if (bare(path) === CARDS) return { body: { items: [{ ...row, book: now.book, href: now.href, revision: now.revision }], next_cursor: null } };
    return undefined;
  }});
  const browser = await chromium.launch();
  try {
    const { page, posted, errors } = await openFilesHost(browser, backend, { width: 360, height: 740 });
    await page.getByRole("option", { name: /Ada Example/ }).click();
    await page.getByText(/Everyone in your household except guests/).filter({ visible: true }).waitFor({ timeout: 5000 });
    await page.getByRole("button", { name: "Move to Private" }).click();
    const question = page.getByRole("dialog");
    await question.getByText(/will no longer see this contact/).waitFor();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(360);
    await question.getByRole("button", { name: "Move to Private" }).click();
    await page.getByRole("button", { name: "Move to Household" }).waitFor({ timeout: 5000 });
    await page.getByText(/Only you see this contact/).waitFor();
    expect(moves).toEqual([{ path: `${CARDS}/ada.vcf/move?book=${encodeURIComponent(shared)}`, body: { to: own } }]);
    // Back leads to the list, not to the name that the contact no longer has.
    const paths = posted.filter((call) => call.method === "navigate").map((call) => [call.args["path"], call.args["replace"] ?? false]);
    expect(paths).toEqual([["/contact/0000/ada.vcf", false], ["/contact/1111/new.vcf", true]]);
    await page.getByRole("button", { name: "Back to contacts" }).click();
    await page.getByRole("option", { name: /Ada Example.*Private/ }).waitFor();
    expect(errors).toEqual([]);
  } finally {
    await browser.close();
    await backend.close();
  }
});

const club = { id: "stube:contacts:added:2222", kind: "added", name: "Sailing club", contacts: 0, seen_by: "you", can_change: true };

const CONTACTS_DIST = new URL(
  "../../../../../server/crates/stube-contacts/web/dist/",
  import.meta.url,
).pathname;

/** The page Hub renders for the real Contacts bundle, in one language. */
function contactsPageIn(locale: string): string {
  const bundle = JSON.parse(
    readFileSync(join(CONTACTS_DIST, "stube-bundle.json"), "utf8"),
  ) as { entry: string; css: string[]; contract: string };
  const at = (name: string) => "/ui/modules/contacts/" + name;
  return renderHostPage({
    bridge: hostScript(),
    importMap: (
      JSON.parse(readFileSync(join(SHELL_DIST, "importmap.json"), "utf8")) as {
        imports: Record<string, string>;
      }
    ).imports,
    config: {
      contractVersion: "1.5.0",
      module: { id: "contacts", version: "0.1.0" },
      bundle: {
        entry: at(bundle.entry),
        css: bundle.css.map(at),
        contract: bundle.contract,
      },
      route: "/",
      locale,
      theme: { scheme: "light", contrast: "normal", reducedMotion: true },
    },
  }).html;
}

const keptAt = "2027-01-02T13:05:00Z";
const restorableUntil = "2027-02-01T13:05:00Z";
const deletions = [
  {
    id: "0190aa00-0000-7000-8000-000000000001",
    name: "Corner shop",
    reason: "deleted",
    kept_at: keptAt,
    restorable_until: restorableUntil,
  },
  {
    id: "0190aa00-0000-7000-8000-000000000002",
    name: "Ada Example",
    reason: "replaced",
    kept_at: keptAt,
    restorable_until: restorableUntil,
  },
];
const shopRow = {
  ...row,
  book: club.id,
  href: "shop.vcf",
  name: "Corner shop",
  sort_name: "Corner shop",
  phone: "+1 202 555 0110",
  phones: ["+1 202 555 0110"],
  emails: [],
  company: null,
};

test.skipIf(!contactsBuilt)(
  "restores a deleted contact from Recently deleted inside Hub",
  async () => {
    const books = [...both.body.items, club];
    let restored = false;
    let pageReads = 0;
    const backend = await startBackend({
      hostPage: contactsHostPage(),
      api: ({ path, method }) => {
        const asset = contactsAsset(path);
        if (asset) return asset;
        const pathname = new URL(path, "http://stube.test").pathname;
        if (pathname === "/api/contacts/v1/books") return { body: { items: books } };
        if (pathname === "/api/contacts/v1/books/2222/deletions") {
          pageReads++;
          return { body: { items: deletions, next_cursor: null } };
        }
        if (
          method === "POST" &&
          pathname ===
            `/api/contacts/v1/books/2222/deletions/${deletions[0]?.id ?? ""}/restore`
        ) {
          restored = true;
          return {
            body: {
              book: club.id,
              href: "shop.vcf",
              revision: "one",
              contact,
            },
          };
        }
        if (bare(path) === CARDS)
          return {
            body: {
              items: restored ? [row, shopRow] : [row],
              next_cursor: null,
            },
          };
        return undefined;
      },
    });
    const browser = await chromium.launch();
    try {
      const { page, errors } = await openFilesHost(browser, backend, {
        width: 360,
        height: 740,
        timezoneId: "Europe/Berlin",
      });
      await page.getByRole("button", { name: "All 3 address books" }).click();
      await page.getByRole("button", { name: "More for Sailing club" }).click();
      await page.getByRole("menuitem", { name: "Recently deleted" }).click();
      const dialog = page.getByRole("dialog", { name: "Recently deleted" });
      await dialog.getByText("Corner shop").waitFor();
      await dialog.getByText(/Version before the change/).waitFor();
      expect(pageReads).toBe(1);
      expect(
        await page.evaluate(() => document.documentElement.scrollWidth),
      ).toBeLessThanOrEqual(360);
      await dialog.getByRole("button", { name: "Restore Corner shop" }).click();
      await dialog.waitFor({ state: "detached" });
      await page.getByRole("option", { name: /Corner shop/ }).waitFor();
      expect(restored).toBe(true);
      const post = backend.requests.find(({ method }) => method === "POST");
      expect(post?.path).toBe(
        `/api/contacts/v1/books/2222/deletions/${deletions[0]?.id ?? ""}/restore`,
      );
      expect(post?.headers["idempotency-key"]).toBeTruthy();
      expect(
        await page.evaluate(() => document.documentElement.scrollWidth),
      ).toBeLessThanOrEqual(360);
      expect(errors).toEqual([]);
    } finally {
      await browser.close();
      await backend.close();
    }
  },
);

const deletedShots = process.env["CONTACTS_DELETED_SHOTS"];
/** The folder with the pictures of the contacts guide. */
const shots = process.env["CONTACTS_SHOTS"];

test.skipIf(!contactsBuilt || !(deletedShots || shots))(
  "draws the recently deleted screens for review",
  async () => {
    if (deletedShots) mkdirSync(deletedShots, { recursive: true });
    const browser = await chromium.launch();
    try {
      for (const locale of ["en-GB", "de"] as const) {
        for (const width of [1000, 360]) {
          for (const state of ["list", "question", "empty"] as const) {
            const backend = await startBackend({
              hostPage: contactsPageIn(locale),
              api: ({ path }) => {
                const asset = contactsAsset(path);
                if (asset) return asset;
                const pathname = new URL(path, "http://stube.test").pathname;
                if (pathname === "/api/contacts/v1/books")
                  return { body: { items: [...both.body.items, club] } };
                if (pathname === "/api/contacts/v1/books/2222/deletions")
                  return {
                    body: {
                      items: state === "empty" ? [] : deletions,
                      next_cursor: null,
                    },
                  };
                if (bare(path) === CARDS)
                  return { body: { items: [row], next_cursor: null } };
                return undefined;
              },
            });
            try {
              const { page, errors } = await openFilesHost(browser, backend, {
                width,
                height: 740,
                timezoneId: "Europe/Berlin",
              });
              const german = locale === "de";
              await page
                .getByRole("button", {
                  name: german ? "Alle 3 Adressbücher" : "All 3 address books",
                })
                .click();
              await page
                .getByRole("button", {
                  name: german ? "Mehr zu Sailing club" : "More for Sailing club",
                })
                .click();
              await page
                .getByRole("menuitem", {
                  name: german ? "Zuletzt gelöscht" : "Recently deleted",
                })
                .click();
              const dialog = page.getByRole("dialog", {
                name: german ? "Zuletzt gelöscht" : "Recently deleted",
              });
              if (state === "empty") {
                await dialog
                  .getByText(
                    german
                      ? "In den letzten 30 Tagen wurde aus diesem Adressbuch nichts gelöscht oder ersetzt."
                      : "Nothing was deleted or replaced in this address book in the last 30 days.",
                  )
                  .waitFor();
              } else {
                await dialog
                  .getByText(
                    german
                      ? "Fassung vor der Änderung am 2. Januar, 14:05. Bis 1. Februar."
                      : "Version before the change on 2 January, 14:05. Until 1 February.",
                  )
                  .waitFor();
                if (state === "question") {
                  await dialog
                    .getByRole("button", {
                      name: german
                        ? "Ada Example wiederherstellen"
                        : "Restore Ada Example",
                    })
                    .click();
                  await page
                    .getByRole("dialog", {
                      name: german
                        ? "Frühere Fassung von „Ada Example“ wiederherstellen?"
                        : "Restore the earlier version of “Ada Example”?",
                    })
                    .waitFor();
                }
              }
              const phone = width === 360;
              if (deletedShots)
                await page.screenshot({
                  path: join(
                    deletedShots,
                    `${state}-${phone ? "360" : "desktop"}-${german ? "de" : "en"}.png`,
                  ),
                  animations: "disabled",
                });
              if (shots && state === "list" && !german)
                await page.screenshot({
                  path: join(
                    shots,
                    phone ? "recently-deleted-phone.png" : "recently-deleted.png",
                  ),
                  animations: "disabled",
                });
              expect(errors).toEqual([]);
            } finally {
              await backend.close();
            }
          }
        }
      }
    } finally {
      await browser.close();
    }
  },
);

test.skipIf(!contactsBuilt)("adds a contact to an added book inside Hub", async () => {
  const items = [...both.body.items] as object[];
  const cards = [row];
  const sent: { path: string; body: unknown }[] = [];
  const backend = await startBackend({ hostPage: contactsHostPage(), api: ({ path, method, body }) => {
    const asset = contactsAsset(path);
    if (asset) return asset;
    if (method === "POST") sent.push({ path, body: JSON.parse(body) });
    if (path.endsWith("/books") && method === "POST") {
      items.push(club);
      return { status: 201, body: club };
    }
    if (path.endsWith("/books")) return { body: { items } };
    if (method === "POST") {
      cards.push({ ...row, book: club.id, href: "new.vcf", name: "Grace Example", sort_name: "Grace Example" });
      return { status: 201, body: cards[1] };
    }
    if (bare(path) === `${CARDS}/new.vcf`) return { body: { book: club.id, href: "new.vcf", revision: "one", contact: { ...contact, name: "Grace Example" } } };
    if (bare(path) === CARDS) return { body: { items: cards, next_cursor: null } };
    return undefined;
  }});
  const browser = await chromium.launch();
  try {
    const { page, posted, errors } = await openFilesHost(browser, backend, { width: 360, height: 740 });
    await page.getByRole("button", { name: "More actions" }).click();
    await page.getByRole("menuitem", { name: "New address book" }).click();
    await page.getByLabel("Name", { exact: true }).fill("Sailing club");
    await page.getByRole("button", { name: "Add address book" }).click();
    await page.getByRole("button", { name: "All 3 address books" }).waitFor({ timeout: 5000 });
    await page.getByRole("button", { name: "New contact" }).click();
    await page.getByRole("radio", { name: "Sailing club" }).check();
    await page.getByLabel("First name").fill("Grace");
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(360);
    await page.getByRole("button", { name: "Save" }).click();
    await page.getByRole("article").getByText("Sailing club.").waitFor({ timeout: 5000 });
    expect(sent.map(({ path }) => path)).toEqual(["/api/contacts/v1/books", CARDS]);
    expect(sent[0]?.body).toEqual({ name: "Sailing club" });
    expect(sent[1]?.body).toMatchObject({ book: club.id, first_name: "Grace" });
    expect(posted.filter((call) => call.method === "navigate").at(-1)?.args["path"]).toBe("/contact/added-2222/new.vcf");
    await page.getByRole("button", { name: "Back to contacts" }).click();
    await page.getByRole("option", { name: /Grace Example.*Sailing club/ }).waitFor();
    expect(errors).toEqual([]);
  } finally {
    await browser.close();
    await backend.close();
  }
});

const none = { added: 0, unchanged: 0, kept: 0, replaced: 0, left_out: 0, filled: 0, converted: 0 };
const VCF = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:J\u00f6rg Example\r\nEND:VCARD\r\n";

test.skipIf(!contactsBuilt)("imports a file inside Hub, also after a lost answer", async () => {
  const sent: { path: string; body: string; type: string | undefined }[] = [];
  const backend = await startBackend({ hostPage: contactsHostPage(), api: ({ path, body, headers }) => {
    const asset = contactsAsset(path);
    if (asset) return asset;
    if (path.endsWith("/books")) return both;
    if (!bare(path).endsWith("/import")) return path.startsWith(CARDS) ? { body: { items: [row], next_cursor: null } } : undefined;
    sent.push({ path, body, type: headers["content-type"] });
    // A proxy gives up while the server goes on.
    if (sent.length === 2) return { status: 504, body: { title: "Too late", status: 504 }, type: "application/problem+json" };
    const counts = { ...none, ...(sent.length === 1 ? { added: 1 } : { unchanged: 1 }) };
    return { body: { counts, left_out: [], filled: [], different: [] } };
  }});
  const browser = await chromium.launch();
  try {
    const { page, posted, errors } = await openFilesHost(browser, backend, { width: 360, height: 740 });
    await page.getByRole("button", { name: "More actions" }).click();
    await page.getByRole("menuitem", { name: "Import contacts" }).click();
    expect(await page.getByRole("radio", { name: "Private" }).isChecked()).toBe(true);
    // Hub's picker on Android takes only the media types of this list.
    expect(await page.getByLabel("Contacts file").getAttribute("accept")).toContain("text/x-vcard");
    await page.getByLabel("Contacts file").setInputFiles({ name: "all.vcf", mimeType: "text/x-vcard", buffer: Buffer.from(VCF) });
    await page.getByText(/1 contact will be added to Private/).waitFor({ timeout: 5000 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(360);
    await page.getByRole("button", { name: "Add 1 contact" }).click();
    await page.getByText(/not added twice/).waitFor({ timeout: 5000 });
    await page.getByRole("button", { name: "Try again" }).click();
    await page.getByText("1 contact of this file is in Private now.").waitFor({ timeout: 5000 });
    expect(sent.map(({ path }) => path.split("/import")[1])).toEqual(["?dry_run=true", "?", "?"]);
    expect(new Set(sent.map(({ body }) => body))).toEqual(new Set([VCF]));
    expect(sent[0]?.type).toBe("text/vcard");
    await page.getByRole("button", { name: "Show contacts" }).click();
    await page.getByRole("option", { name: /Ada Example/ }).waitFor();
    const moves = posted.filter((call) => call.method === "navigate").map((call) => [call.args["path"], call.args["replace"] ?? false]);
    expect(moves).toEqual([["/import", false], ["/", true]]);
    expect(errors.filter((error) => !error.includes("504"))).toEqual([]);
  } finally {
    await browser.close();
    await backend.close();
  }
});

/** Set to a folder, it renders the pictures of the guide. */
test.skipIf(!contactsBuilt || !shots)("draws the pictures of the guide", async () => {
  const people = ["Ada Example", "Alma Beispiel", "Ben Muster", "Bo Sample", "Clara Probe", "David Test", "Elif Sample"];
  const items = people.map((name, at) => ({ ...row, book: at % 3 === 1 ? own : shared, href: `${String(at)}.vcf`, name, sort_name: name, phone: `+1 202 555 010${String(at)}`, company: null }));
  const note = (line: number, name: string, reason: string) => ({ line, name, reason });
  const report = {
    counts: { ...none, added: 12, kept: 2, left_out: 1 },
    left_out: [note(214, "Gus Example", "unreadable")],
    filled: [],
    different: [note(1, "Ada Example", "different"), note(38, "Ben Muster", "different")],
  };
  let named = false;
  const backend = await startBackend({ hostPage: contactsHostPage(), api: ({ path }) => contactsAsset(path)
    ?? (bare(path).endsWith("/import") ? { body: report } : undefined)
    ?? (path.endsWith("/books") ? (named ? { body: { items: [...both.body.items, club] } } : both) : undefined)
    ?? (bare(path) === `${CARDS}/0.vcf` ? { body: { book: shared, href: "0.vcf", revision: "one", contact } } : path.startsWith(CARDS) ? { body: { items, next_cursor: null } } : undefined) });
  const browser = await chromium.launch();
  try {
    const { page } = await openFilesHost(browser, backend, { width: 900, height: 620 });
    await page.getByRole("option", { name: /Ada Example/ }).click();
    await page.getByRole("article").getByText("Ski hut").waitFor();
    await page.screenshot({ path: `${shots ?? ""}/contact.png` });
    await page.getByRole("button", { name: "New contact" }).click();
    await page.getByLabel("First name").fill("Finn");
    await page.screenshot({ path: `${shots ?? ""}/form.png` });
    await page.getByRole("button", { name: "Cancel" }).click();
    await page.getByRole("dialog").getByRole("button", { name: "Discard" }).click();
    await page.setViewportSize({ width: 900, height: 860 });
    await page.getByRole("button", { name: "More actions" }).click();
    await page.getByRole("menuitem", { name: "Import contacts" }).click();
    await page.getByLabel("Contacts file").setInputFiles({ name: "contacts.vcf", mimeType: "text/vcard", buffer: Buffer.from(VCF) });
    await page.getByText(/12 contacts will be added/).waitFor();
    await page.screenshot({ path: `${shots ?? ""}/import.png`, animations: "disabled" });
    await page.getByRole("button", { name: "Cancel" }).click();
    // On a phone, with one of the contacts in an address book that was added.
    named = true;
    await page.setViewportSize({ width: 390, height: 640 });
    await page.getByRole("button", { name: "Back to contacts" }).click();
    await page.getByRole("button", { name: "More actions" }).click();
    await page.getByRole("menuitem", { name: "Refresh" }).click();
    await page.getByRole("button", { name: "All 3 address books" }).click();
    await page.getByRole("dialog").getByText("Sailing club", { exact: true }).waitFor();
    await page.screenshot({ path: `${shots ?? ""}/books.png`, animations: "disabled" });
  } finally {
    await browser.close();
    await backend.close();
  }
});
