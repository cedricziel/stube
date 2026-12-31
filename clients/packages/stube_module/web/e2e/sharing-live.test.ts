import { readFileSync } from "node:fs";
import { chromium, type Browser, type Page } from "playwright";
import { afterAll, beforeAll, expect, it } from "vitest";

/**
 * One person adds a task list and an address book and shares them from the page. The other person
 * sees them on their own page until the share ends, and a third person never does. The tests of the modules use a stand-in for the
 * server, so only this one shows that page and server agree. Runs under `scripts/live-server.py`
 * with `STUBE_LIVE_HOST=localhost` and `STUBE_LIVE_MEMBERS=3`, and is skipped without it.
 */
interface Person {
  readonly cookies: Record<string, string>;
}
interface Live extends Person {
  readonly origin: string;
  readonly other: Person;
  readonly third: Person;
}
const file = process.env["STUBE_LIVE"];
const live = file ? (JSON.parse(readFileSync(file, "utf8")) as Live) : undefined;

let browser: Browser;
beforeAll(async () => {
  if (live) browser = await chromium.launch();
});
afterAll(async () => {
  await browser?.close();
});

async function open(app: string, person: Person | undefined): Promise<Page> {
  const context = await browser.newContext({ viewport: { width: 1200, height: 760 } });
  const url = (live?.origin ?? "").replace("http:", "https:");
  const cookies = Object.entries(person?.cookies ?? {});
  await context.addCookies(cookies.map(([name, value]) => ({ name, value, url, secure: true })));
  const page = await context.newPage();
  page.setDefaultTimeout(20_000);
  await page.goto(`${live?.origin ?? ""}/app/${app}`);
  return page;
}
const press = (page: Page, name: string): Promise<void> => page.getByRole("button", { name, exact: true }).click();

/** Shares what the open dialog is about with Robin, who may only look at it. */
async function share(page: Page, question: string): Promise<void> {
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("combobox", { name: "Share with" }).click();
  await page.getByRole("option", { name: "Robin", exact: true }).click();
  await dialog.getByRole("button", { name: "Share", exact: true }).click();
  await dialog.getByText(question).waitFor();
  await dialog.getByRole("button", { name: "Share", exact: true }).click();
  await dialog.getByRole("button", { name: "Remove access for Robin" }).waitFor();
  await dialog.getByRole("button", { name: "Done" }).click();
}
async function stop(page: Page): Promise<void> {
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Remove access for Robin" }).click();
  await dialog.getByRole("button", { name: "Stop sharing" }).click();
  await dialog.getByRole("button", { name: "Remove access for Robin" }).waitFor({ state: "detached" });
  await dialog.getByRole("button", { name: "Done" }).click();
}

it.skipIf(!live)("shares_a_task_list_from_the_page", async () => {
  const [alex, robin, kim] = await Promise.all([live, live?.other, live?.third].map((person) => open("tasks", person)));
  if (!alex || !robin || !kim) throw new Error("three pages");
  await press(alex, "New list");
  await alex.getByLabel("List name").fill("Move house");
  await press(alex, "Create");
  await alex.getByText("Only you can see and edit the tasks in this list.").waitFor();
  await alex.getByRole("textbox", { name: "Task", exact: true }).fill("Pack the boxes");
  await press(alex, "Add");
  await alex.getByText("Pack the boxes").waitFor();

  const list = robin.getByRole("button", { name: "Move house", exact: true });
  await robin.reload();
  await robin.getByRole("button", { name: "Shopping", exact: true }).waitFor();
  expect(await list.count()).toBe(0);

  await press(alex, "Share");
  await share(alex, "Robin will see the 1 task in “Move house”.");
  await alex.getByText("You and Robin can see the tasks in this list.").waitFor();
  await robin.reload();
  await list.click();
  await robin.getByText("Pack the boxes").waitFor();
  expect(await robin.getByRole("textbox", { name: "Task", exact: true }).count()).toBe(0);
  // Kim gets no list, also with the address that Robin has now.
  await kim.goto(robin.url());
  await kim.getByRole("button", { name: "Shopping", exact: true }).waitFor();
  expect(await kim.getByText(/Move house|Pack the boxes/).count()).toBe(0);

  await press(alex, "Share");
  await stop(alex);
  await alex.getByText("Only you can see and edit the tasks in this list.").waitFor();
  // Robin's page still has the address of the list.
  await robin.reload();
  await robin.getByRole("button", { name: "Shopping", exact: true }).waitFor();
  expect(await list.count()).toBe(0);
  expect(await robin.getByText("Pack the boxes").count()).toBe(0);
});

it.skipIf(!live)("shares_an_address_book_from_the_page", async () => {
  const [alex, robin, kim] = await Promise.all([live, live?.other, live?.third].map((person) => open("contacts", person)));
  if (!alex || !robin || !kim) throw new Error("three pages");
  const books = async (page: Page, step: string): Promise<void> => {
    await page.getByRole("button", { name: /address books$/ }).click();
    await press(page, "More for Sailing club");
    await page.getByRole("menuitem", { name: step }).click();
  };
  await press(alex, "More actions");
  await alex.getByRole("menuitem", { name: "New address book" }).click();
  await alex.getByRole("textbox", { name: "Name", exact: true }).fill("Sailing club");
  await press(alex, "Add address book");
  await press(alex, "New contact");
  await alex.getByRole("radio", { name: /Sailing club/ }).check();
  await alex.getByRole("textbox", { name: "First name" }).fill("Ada");
  await press(alex, "Save");
  await alex.getByRole("option", { name: /Ada/ }).waitFor();

  const card = robin.getByRole("option", { name: /Ada/ });
  await robin.reload();
  await robin.getByText("No contacts yet").waitFor();

  await books(alex, "Share address book");
  await share(alex, "Robin will see the 1 contact in “Sailing club”.");
  await robin.reload();
  await card.click();
  await robin.getByText("You and other people can see this contact. You can only look at it.").waitFor();
  expect(await robin.getByRole("button", { name: "Edit", exact: true }).count()).toBe(0);
  // Kim gets no contact, also with the address that Robin has now.
  await kim.goto(robin.url());
  await kim.reload();
  await kim.getByText("No contacts yet").waitFor();
  expect(await kim.getByText(/Ada|Sailing club/).count()).toBe(0);

  await books(alex, "Share address book");
  await stop(alex);
  // Robin's page still has the address of the contact.
  await robin.reload();
  await robin.getByText("No contacts yet").waitFor();
  expect(await card.count()).toBe(0);
});
