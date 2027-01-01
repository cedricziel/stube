import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import { keepHidden, lastHidden } from "../src/hiding.ts";
import {
  ada,
  added,
  Fake,
  own,
  person,
  problem,
  shared,
  shop,
  show,
  sound,
} from "./fake.ts";

afterEach(() => {
  cleanup();
  document.body.replaceChildren();
});

const club = () => ({
  id: added,
  kind: "added" as const,
  name: "Sailing club",
  contacts: 2,
});

/** Ada is in the club's book, the shop in the household's, and Zoe in the private one. */
async function start(width = 360, books = [club()]) {
  const fake = new Fake({ "shop.vcf": shop });
  fake.put("zoe.vcf", person({ name: "Zoe Example" }), own);
  if (books.length) fake.put("ada.vcf", ada, added);
  fake.books.push(...books);
  const shown = show(fake, width);
  await shown.view.findByRole("option", { name: /Corner shop/ });
  return { fake, ...shown, dialog: () => dialog(shown.view) };
}
const dialog = async (view: ReturnType<typeof show>["view"]) =>
  within(await view.findByRole("dialog"));
const labels = (found: HTMLElement[]) =>
  found.map((radio) =>
    (radio as HTMLInputElement).labels?.[0]?.textContent.trim(),
  );
const rows = (view: ReturnType<typeof show>["view"]) =>
  view
    .queryAllByRole("option")
    .map((row) => row.textContent.replace(/\s+/g, " ").trim());

test("adds a book that only you see", async () => {
  const { fake, container, view, menu, press, type, dialog } = await start(
    360,
    [],
  );
  await menu("New address book");
  const asked = await dialog();
  asked.getByText(/^Only you see this address book and the contacts in it/);
  await sound(container);
  const detail =
    "Private and Household are the names of the address books that everyone has.";
  fake.next.push(() =>
    problem(400, "No", { errors: [{ pointer: "/name", detail }] }),
  );
  await type("Name", " household ");
  await press("Add address book");
  await asked.findByText(detail);
  await type("Name", "Sailing club");
  await press("Add address book");
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(fake.sent("POST").map(({ body }) => body)).toEqual([
    { name: "household" },
    { name: "Sailing club" },
  ]);
  expect(fake.ctx.calls.toast[0]?.message).toBe("Sailing club added");
  await view.findByRole("button", { name: "All 3 address books" });
  await sound(container);
});

test("adds a book once after a lost answer", async () => {
  const { fake, press, menu, type, dialog } = await start(360, []);
  await menu("New address book");
  fake.next.push(() => Promise.reject(new Error("lost")));
  await type("Name", "Sailing club");
  await press("Add address book");
  await (await dialog()).findByText(/it is added only once/);
  await press("Try again");
  await waitFor(() => {
    expect(fake.books).toHaveLength(3);
  });
  const [first, second] = fake.sent("POST");
  expect(first?.key).toBeTruthy();
  expect(second).toEqual(first);
});

test("a guest adds no book", async () => {
  const fake = new Fake({});
  fake.put("zoe.vcf", person({ name: "Zoe Example" }), own);
  fake.books = fake.books.filter(({ id }) => id === own);
  const { view } = show(fake);
  await view.findByRole("option", { name: /Zoe/ });
  await fireEvent.click(view.getByRole("button", { name: "More actions" }));
  await view.findByRole("menuitem", { name: "Import contacts" });
  expect(view.queryByRole("menuitem", { name: /address book/ })).toBeNull();
});

test("offers every book in the form, the import and the move", async () => {
  const { fake, container, view, press, menu, choose, dialog } = await start();
  const all = ["Private", "Sailing club", "Household"];
  await press("New contact");
  expect(labels(await view.findAllByRole("radio"))).toEqual(all);
  expect(
    view.getByRole<HTMLInputElement>("radio", { name: "Private" }).checked,
  ).toBe(true);
  await fireEvent.click(view.getByRole("radio", { name: "Sailing club" }));
  await view.findByText(/^Only you see this contact/);
  await sound(container);
  await fireEvent.click(view.getByRole("radio", { name: "Private" }));
  await press("Cancel");
  await menu("Import contacts");
  expect(labels(await view.findAllByRole("radio"))).toEqual(all);
  await press("Cancel");

  await choose(/Ada/);
  await press("Move to another address book");
  let asked = await dialog();
  expect(labels(asked.getAllByRole("radio"))).toEqual(["Private", "Household"]);
  await sound(container);
  await press("Continue");
  asked = await dialog();
  await asked.findByText("Only you see it there, as now.");
  await press("Cancel");
  await press("Move to another address book");
  asked = await dialog();
  await fireEvent.click(asked.getByRole("radio", { name: "Household" }));
  await press("Continue");
  await (
    await dialog()
  ).findByText(/^Everyone in your household except guests will see/);
  await press("Move to Household");
  await waitFor(() => {
    expect(fake.sent("POST")[0]?.body).toEqual({ to: shared });
  });
  await view.findByText(/^Everyone in your household except guests can see/);
});

test("a link leads to a contact in an added book", async () => {
  const fake = new Fake({}, "/contact/added-2222/ada.vcf");
  fake.books.push(club());
  fake.put("ada.vcf", ada, added);
  const { view } = show(fake);
  await view.findByText("Ski hut");
  expect(view.getByText("Sailing club.")).toBeTruthy();
  expect(fake.ctx.route.path).toBe("/contact/added-2222/ada.vcf");
});

test("many books make a list that opens", async () => {
  const more = [1, 2, 3].map((n) => ({
    ...club(),
    id: `${added}${String(n)}`,
    name: `Club ${String(n)}`,
  }));
  const { view, press } = await start(360, [club(), ...more]);
  await press("New contact");
  const list = await view.findByRole("combobox", { name: "Address book" });
  expect(view.queryByRole("radio")).toBeNull();
  await fireEvent.click(list);
  expect(view.getAllByRole("option", { name: /^Club/ })).toHaveLength(3);
});

test("says the book of each contact", async () => {
  const { container, view } = await start();
  expect(rows(view)).toEqual([
    expect.stringMatching(/Ada Example.*Sailing club$/),
    expect.stringMatching(/Corner shop \+1 202 555 0110$/),
    expect.stringMatching(/Zoe Example.*Private$/),
  ]);
  view.getByText("Only you see contacts with a lock.");
  await sound(container);
});

test("keeps a hidden book hidden after a reload", async () => {
  const { fake, container, view, press, dialog } = await start();
  await press("All 3 address books");
  const box = (await dialog()).getByRole("checkbox", { name: "Sailing club" });
  await sound(container);
  await fireEvent.click(box);
  await press("Done");
  await view.findByRole("button", { name: "2 of 3 address books" });
  await waitFor(() => {
    expect(rows(view)).toHaveLength(2);
  });
  cleanup();
  const again = show(fake);
  await again.view.findByRole("button", { name: "2 of 3 address books" });
  await waitFor(() => {
    expect(rows(again.view)).toHaveLength(2);
  });
  expect(again.view.queryByRole("option", { name: /Ada/ })).toBeNull();
  // What a person puts into it is not hidden from them.
  await again.press("New contact");
  await fireEvent.click(
    await again.view.findByRole("radio", { name: "Sailing club" }),
  );
  await again.type("First name", "Grace");
  await again.press("Save");
  await again.view.findByRole("button", { name: "All 3 address books" });
});

test("hidden contacts do not end the list", async () => {
  const fake = new Fake({ "zz.vcf": person({ name: "Zz Example" }) });
  fake.books.push(club());
  for (let n = 0; n < 450; n++)
    fake.put(`c${String(n)}.vcf`, person({ name: `Club ${String(n)}` }), added);
  const { view, press, dialog } = show2(fake);
  await view.findByRole("option", { name: /Club 0/ });
  await press("All 3 address books");
  await fireEvent.click(
    (await dialog()).getByRole("checkbox", { name: "Sailing club" }),
  );
  await press("Done");
  await view.findByRole("option", { name: /Zz Example/ });
  expect(rows(view)).toHaveLength(1);
});
function show2(fake: Fake) {
  const shown = show(fake);
  return { ...shown, dialog: () => dialog(shown.view) };
}

test("a new search stops the reading for the old one", async () => {
  const fake = new Fake({ "zz.vcf": person({ name: "Zz Example" }) });
  fake.books.push(club());
  keepHidden(fake.ctx.session, [added]);
  const row = fake.row(fake.put("ada.vcf", ada, added));
  let answer: () => void = () => undefined;
  const late = new Promise<void>((resolve) => (answer = resolve));
  // The first page has only hidden contacts, so the old search would ask for the next one.
  fake.next.push(async () => {
    await late;
    return Response.json({ items: [row], next_cursor: "200" });
  });
  const { view, type } = show(fake);
  await waitFor(() => {
    expect(fake.sent("GET")).toHaveLength(1);
  });
  await type(/^Find by name/, "Zz");
  await waitFor(() => {
    expect(fake.sent("GET")).toHaveLength(2);
  });
  answer();
  await view.findByRole("option", { name: /Zz Example/ });
  await new Promise((resolve) => setTimeout(resolve, 100));
  expect(fake.sent("GET").filter(({ url }) => url.includes("cursor"))).toEqual(
    [],
  );
});

test("reads no contacts when every book is hidden", async () => {
  const fake = new Fake({ "shop.vcf": shop });
  keepHidden(fake.ctx.session, [own, shared]);
  const { view } = show(fake);
  await view.findByText("No address book is chosen");
  expect(fake.sent("GET")).toEqual([]);
});

test("forgets a hidden book that is not there any more", async () => {
  const fake = new Fake({ "shop.vcf": shop });
  fake.books.push(club());
  keepHidden(fake.ctx.session, ["stube:contacts:added:9999"]);
  const { view } = show(fake);
  await view.findByRole("button", { name: "All 3 address books" });
  expect(lastHidden(fake.ctx.session)).toEqual([]);
});

test("says how many contacts go and that they can come back, and restores a book", async () => {
  const { fake, container, view, press, menu, choose, dialog } = await start();
  await choose(/Ada/);
  await view.findByText("Ski hut");
  await press("Back to contacts");
  await press("All 3 address books");
  await press("More for Sailing club");
  await fireEvent.click(await view.findByRole("menuitem", { name: "Delete" }));
  const asked = await dialog();
  asked.getByText(
    "This deletes the address book with its 2 contacts, also on your phones. You can restore it for 30 days under More actions, Deleted address books.",
  );
  await sound(container);
  await press("Delete address book");
  await waitFor(() => {
    expect(rows(view)).toHaveLength(2);
  });
  expect(fake.ctx.calls.toast[0]?.message).toBe("Sailing club deleted");
  await menu("Deleted address books");
  await (await dialog()).findByText(/^2 contacts, until .*2027/);
  await sound(container);
  await press("Restore Sailing club");
  await waitFor(() => {
    expect(rows(view)).toHaveLength(3);
  });
  expect(
    fake.requests
      .filter(({ method }) => method !== "GET")
      .map(({ method, url }) => `${method} ${url}`),
  ).toEqual([
    "DELETE /api/contacts/v1/books/2222",
    "POST /api/contacts/v1/books/2222/restore",
  ]);
});

test("the page of a contact closes with its book", async () => {
  const { fake, view, press, choose } = await start(1000);
  await choose(/Ada/);
  await view.findByText("Ski hut");
  await press("All 3 address books");
  await press("More for Sailing club");
  await fireEvent.click(await view.findByRole("menuitem", { name: "Delete" }));
  await press("Delete address book");
  await waitFor(() => {
    expect(fake.ctx.route.path).toBe("/");
  });
  expect(view.queryByText("Ski hut")).toBeNull();
});

test("renames a book, but not the two that everyone has", async () => {
  const { fake, view, press, type } = await start();
  await press("All 3 address books");
  await press("More for Private");
  await view.findByRole("menuitem", { name: "Save Private as a file" });
  expect(view.queryByRole("menuitem", { name: /Rename|Delete/ })).toBeNull();
  await fireEvent.keyDown(document.activeElement ?? document.body, {
    key: "Escape",
  });
  await press("More for Sailing club");
  await fireEvent.click(await view.findByRole("menuitem", { name: "Rename" }));
  await type("Name", "Rowing club");
  await press("Save");
  await view.findByText("Rowing club");
  expect(fake.sent("PATCH").map(({ url, body }) => [url, body])).toEqual([
    ["/api/contacts/v1/books/2222", { name: "Rowing club" }],
  ]);
});
