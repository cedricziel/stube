import { cleanup, fireEvent, waitFor } from "@testing-library/svelte";
import { afterEach, expect, test, vi } from "vitest";
import {
  own,
  route,
  shared,
  ada,
  entry,
  Fake,
  person,
  place,
  problem,
  shop,
  show,
  sound,
} from "./fake.ts";
import { check, draftOf, inWords, newEntry } from "../src/form.ts";

afterEach(() => {
  cleanup();
  document.body.replaceChildren();
});

/** The form of Ada, or of a new contact, on a phone or beside the list. */
async function open(what: "edit" | "new", width = 360, contact = ada) {
  const fake = new Fake({ "ada.vcf": contact, "shop.vcf": shop });
  const shown = show(fake, width);
  if (what === "edit") {
    await shown.choose(new RegExp(contact.name));
    await shown.press("Edit");
  } else await shown.press("New contact");
  await shown.view.findByRole("form");
  return { fake, ...shown };
}
/** What a screen reader says about a field besides its name. */
const described = (field: HTMLElement) =>
  (field.getAttribute("aria-describedby") ?? "")
    .split(" ")
    .map((id) => document.getElementById(id)?.textContent)
    .join(" ");
const lost = () => Promise.reject(new Error("lost"));
const settled = () => new Promise((resolve) => setTimeout(resolve, 30));

test("adds and removes numbers, emails and addresses", async () => {
  const { fake, container, view, press, row } = await open("edit");
  await sound(container);
  await press("Remove number 2");
  // The entry that took its place, so that the keyboard can go on.
  const second = view.getByRole("group", { name: "Number 2" });
  expect(second.contains(document.activeElement)).toBe(true);
  await press("Add number");
  await (await row("Number 3")).type("Number", "+1 202 555 0177");
  await (await row("Number 3")).pick("Label", "Own words");
  await (await row("Number 3")).type("Own label", "Boat");
  await (await row("Email 1")).type("Email address", "new@example.test");
  // An emptied entry is a removed one.
  await (await row("Email 2")).type("Email address", " ");
  await press("Add address");
  await (await row("Address 2")).type("City", "Shelbyville");
  await sound(container);
  await press("Save");
  await view.findByText("Boat");
  const [sent] = fake.sent("PATCH");
  expect(sent?.url).toBe(
    `/api/contacts/v1/cards/ada.vcf?book=${encodeURIComponent(shared)}`,
  );
  expect(sent?.body).toEqual({
    phones: [{ id: 0 }, { id: 2 }, { value: "+1 202 555 0177", label: "Boat" }],
    emails: [{ id: 0, value: "new@example.test" }],
    addresses: [{ id: 0 }, { city: "Shelbyville", label: "work" }],
  });
  expect(fake.ctx.route.path).toBe(route("ada.vcf"));
  expect(fake.ctx.calls.navigate.at(-1)?.replace).toBe(true);
  expect(document.activeElement?.textContent).toContain("Dr. Ada Example");
  expect(fake.ctx.calls.toast[0]?.message).toBe("Contact saved");
});

test("sends only what changed", async () => {
  const { fake, view, press, type, row } = await open("edit");
  await type("Job title", "Director");
  await type("Day", "31");
  await press("Save");
  // The year stays unknown. April has no such day.
  expect(view.getByText(/Choose a day and a month that exist/)).toBeTruthy();
  expect(described(view.getByLabelText("Day"))).toMatch(/day and a month/);
  expect(fake.sent("PATCH")).toEqual([]);
  await type("Day", "3");
  await (await row("Number 3")).pick("Label", "Work fax");
  await press("Save");
  await view.findByText("Director · Example Works");
  expect(fake.sent("PATCH")[0]?.body).toEqual({
    job_title: "Director",
    birthday: "--04-03",
    phones: [{ id: 0 }, { id: 1 }, { id: 2, label: "work fax" }],
  });
  await press("Edit");
  await press("Save");
  await view.findByRole("button", { name: "Edit" });
  expect(fake.sent("PATCH")).toHaveLength(1);
});

test("makes a contact from any name, number or email", async () => {
  const { fake, container, view, press, type, row } = await open("new");
  await sound(container);
  expect(document.activeElement).toBe(view.getByLabelText("First name"));
  await press("Save");
  expect(document.activeElement).toBe(view.getByLabelText("First name"));
  expect(view.getByText(/Enter a name, a company/)).toBeTruthy();
  expect(fake.sent("POST")).toEqual([]);
  await type("First name", " Cy ");
  await (await row("Number 1")).type("Number", "5");
  await press("Save");
  await view.findByRole("heading", { name: "Cy" });
  expect(fake.sent("POST")[0]?.body).toEqual({
    book: own,
    first_name: "Cy",
    phones: [{ value: "5", label: "mobile" }],
  });
  // Back leads to the list, not to the form.
  expect(fake.ctx.route.path).toBe("/contact/1111/new.vcf");
  expect(fake.ctx.calls.navigate).toEqual([
    { path: "/new", replace: false },
    { path: "/contact/1111/new.vcf", replace: true },
  ]);
});

test("shows the name in lists when someone chose it", async () => {
  const neighbour = { ...ada, name: "Our neighbour" };
  const { fake, view, press, type, value } = await open("edit", 360, neighbour);
  expect(value("Shown as")).toBe("Our neighbour");
  await type("Last name", "Sample");
  await type("Shown as", "");
  await press("Save");
  await view.findByRole("button", { name: "Edit" });
  expect(fake.sent("PATCH")[0]?.body).toEqual({
    last_name: "Sample",
    name: "",
  });
});

test("keeps a value it cannot read", async () => {
  const hidden = person({
    name: "Bo",
    first_name: "Bo",
    phones: [{ ...entry("", "work"), readable: false }, entry("5", "home", 1)],
    unreadable: ["birthday", "notes"],
  });
  const { fake, container, view, press, row } = await open("edit", 360, hidden);
  expect(view.getByRole("group", { name: "Number 1" }).textContent).toContain(
    "Saved by another app",
  );
  expect(view.queryByLabelText("Day")).toBeNull();
  expect(view.getByLabelText<HTMLTextAreaElement>("Notes").disabled).toBe(true);
  await sound(container);
  await (await row("Number 2")).type("Number", "6");
  await press("Save");
  await view.findByRole("link", { name: "6" });
  expect(fake.sent("PATCH")[0]?.body).toEqual({
    phones: [{ id: 0 }, { id: 1, value: "6" }],
  });
});

test("keeps name parts it cannot read", async () => {
  const hidden = person({ name: "Bo", unreadable: ["name", "name_parts"] });
  const { view } = await open("edit", 360, hidden);
  for (const label of ["First name", "Last name", "Suffix", "Shown as"]) {
    const field = view.getByLabelText<HTMLInputElement>(label);
    expect(field.disabled, label).toBe(true);
    expect(described(field)).toContain("Saved by another app");
  }
});

test("keeps a saved entry without a value", async () => {
  const half = person({
    name: "Bo",
    first_name: "Bo",
    phones: [entry("", "work"), entry("5", "home", 1)],
    addresses: [place({ label: "home" })],
  });
  const { fake, view, press, row } = await open("edit", 360, half);
  await (await row("Number 2")).type("Number", "6");
  await press("Save");
  await view.findByRole("link", { name: "6" });
  expect(fake.sent("PATCH")[0]?.body).toEqual({
    phones: [{ id: 0 }, { id: 1, value: "6" }],
  });
  await press("Edit");
  await press("Remove number 1");
  await press("Save");
  await view.findByRole("button", { name: "Edit" });
  expect(fake.sent("PATCH")[1]?.body).toEqual({ phones: [{ id: 1 }] });

  // Nothing is not a contact, and not something that the person had typed.
  const before = draftOf(person({ phones: [entry("")] }), [], []);
  expect(check(before)).toHaveProperty("first_name");
  const draft = { ...before, phones: [...before.phones, newEntry("home")] };
  draft.phones[1] = { ...newEntry("home"), value: "7" };
  expect(inWords(before, draft, "en")).toEqual([["Phone numbers", "Home: 7"]]);
});

test("shows the newer contact after a conflict", async () => {
  const { fake, container, view, press, type, value } = await open("edit");
  await type("Notes", "Call before 6.");
  const newer = { ...ada, company: "New Works" };
  fake.put("ada.vcf", newer);
  await press("Save");
  await view.findByText(/Someone else changed this contact/);
  expect(value("Company")).toBe("New Works");
  expect(value("Notes")).toBe(ada.notes);
  await waitFor(() => {
    expect(document.activeElement?.textContent).toContain("Call before 6.");
  });
  await sound(container);
  // What was typed before is still there after someone was faster again.
  await type("Job title", "Director");
  fake.put("ada.vcf", newer);
  await press("Save");
  await waitFor(() => {
    expect(document.activeElement?.textContent).toContain("Director");
  });
  expect(document.activeElement?.textContent).toContain("Call before 6.");
  await press("Save");
  await view.findByText(/Nothing is changed yet/);
  expect(fake.sent("PATCH")).toHaveLength(2);
  await type("Notes", "Call before 6.");
  await press("Save");
  await view.findByRole("button", { name: "Edit" });
  expect(fake.cards.get("ada.vcf")?.contact.notes).toBe("Call before 6.");
});

test("retries the same save", async () => {
  const { fake, view, press, type, value } = await open("new");
  await type("First name", "Cy");
  fake.next.push(lost, () => problem(503));
  await press("Save");
  await view.findByText(/may already be in the address book/);
  await waitFor(() => {
    expect(document.activeElement?.getAttribute("role")).toBe("alert");
  });
  expect(
    view.getByLabelText("First name").closest("fieldset:disabled"),
  ).toBeTruthy();
  await press("Try again");
  await view.findByText(/may already be in the address book/);
  await press("Try again");
  await view.findByRole("heading", { name: "Cy" });
  const [first, ...others] = fake.sent("POST");
  expect(first?.key).toBeTruthy();
  expect(others).toEqual([first, first]);

  cleanup();
  const old = await open("new");
  await old.type("First name", "Cy");
  old.fake.next.push(lost);
  await old.press("Save");
  const again = await old.view.findByRole("button", { name: "Try again" });
  const now = vi.spyOn(Date, "now").mockReturnValue(Date.now() + 86_400_000);
  await fireEvent.click(again);
  now.mockRestore();
  // It would make a second contact, so the person has to look first.
  await old.view.findByText(/too old to repeat/);
  expect(old.fake.sent("POST")).toHaveLength(1);
  expect(value).toBeTruthy();
  expect(old.value("First name")).toBe("Cy");
});

test.each([408, 409, 429, 502])(
  "a save that ends in %i is only repeated as it was",
  async (status) => {
    const { fake, view, press, type } = await open("new");
    await type("First name", "Cy");
    fake.next.push(() => problem(status));
    await press("Save");
    await press("Try again");
    await view.findByRole("heading", { name: "Cy" });
    const [first, ...others] = fake.sent("POST");
    expect(others).toEqual([first]);
  },
);

test("says which entry is wrong and why", async () => {
  const { fake, view, press, row, value, type } = await open("edit");
  await press("Remove number 1");
  await (await row("Number 2")).type("Number", "none");
  await type("Notes", "Kept");
  const detail = "Enter a phone number with digits.";
  fake.next.push(() =>
    problem(400, "Validation failed", {
      errors: [{ pointer: "/phones/1/value", detail }],
    }),
  );
  await press("Save");
  const field = await view.findByText(detail);
  expect(view.getByRole("group", { name: "Number 2" }).contains(field)).toBe(
    true,
  );
  await waitFor(() => {
    expect((document.activeElement as HTMLInputElement).value).toBe("none");
  });
  for (const [status, words] of [
    [507, /Household is full/],
    [413, /too large/],
  ] as const) {
    fake.next.push(() => problem(status));
    await press("Save");
    await view.findByText(words);
    expect(value("Notes")).toBe("Kept");
  }
});

const forged = () =>
  problem(403, "Reload the page", {
    type: "urn:stube:problem:web:csrf-failed",
  });
test.each([
  ["the sign-in ended", () => problem(401)],
  ["another tab signed in again", forged],
])("a save keeps the draft when %s", async (_, answer) => {
  const { fake, view, press, type, value } = await open("edit");
  await type("Notes", "Kept");
  fake.next.push(answer);
  await press("Save");
  await view.findByText(/You are signed out/);
  expect(value("Notes")).toBe("Kept");
  await press("Save");
  await view.findByRole("button", { name: "Edit" });
  expect(fake.sent("PATCH")).toHaveLength(2);
});

test("a lost access closes the form and clears what was typed", async () => {
  const { fake, container, view, press, type } = await open("edit", 900);
  await type("Notes", "Private words");
  fake.refuses = 403;
  await press("Save");
  await view.findByRole("alert");
  expect(view.queryByRole("form")).toBeNull();
  expect(container.innerHTML).not.toMatch(/Private words|Ada/);
});

test("a deleted contact says what was typed", async () => {
  const { fake, view, press, type } = await open("edit");
  await type("Notes", "Kept words");
  fake.cards.delete("ada.vcf");
  await press("Save");
  await view.findByText(/so nothing was saved/);
  expect(view.getByText("Kept words")).toBeTruthy();
  await press("Close");
  await view.findByText(/not in the address book any more/);
  expect(fake.ctx.route.path).toBe("/");
});

/** Ends a search that runs behind the open form with this answer. */
async function searchEnds(answer: () => Response | Promise<Response>) {
  const shown = await open("edit", 900);
  await shown.type("Notes", "Kept");
  shown.fake.next.push(answer);
  await shown.type(/Find by name/, "x");
  await waitFor(() => {
    expect(shown.fake.requests.at(-1)?.url).toContain("q=x");
  });
  await settled();
  return shown;
}
test("a failed load behind the form keeps it", async () => {
  expect((await searchEnds(lost)).value("Notes")).toBe("Kept");
  cleanup();
  const out = await searchEnds(() => problem(401));
  expect(await out.view.findByText(/You are signed out/)).toBeTruthy();
  expect(out.value("Notes")).toBe("Kept");
  cleanup();
  const denied = await searchEnds(() => problem(403));
  await waitFor(() => {
    expect(denied.view.queryByRole("form")).toBeNull();
  });
});

test("cancel_asks_when_something_was_typed", async () => {
  const { fake, view, press, type, value } = await open("new");
  await type("First name", "Cy");
  await press("Cancel");
  await view.findByRole("dialog", { name: "Discard what you entered?" });
  await press("Keep editing");
  expect(value("First name")).toBe("Cy");
  await press("Cancel");
  await press("Discard");
  await waitFor(() => {
    expect(view.queryByRole("form")).toBeNull();
  });
  expect(fake.ctx.route.path).toBe("/");
  expect(fake.sent("POST")).toEqual([]);

  await press("New contact");
  await press("Cancel");
  await waitFor(() => {
    expect(view.queryByRole("form")).toBeNull();
  });
  expect(view.queryByRole("dialog")).toBeNull();
});

test("a new contact is no contact of the list", async () => {
  const { view, press, choose } = await open("edit", 900);
  const chosen = () =>
    view.getByRole("option", { name: /Ada/ }).getAttribute("aria-selected");
  expect(chosen()).toBe("true");
  await press("New contact");
  await view.findByRole("heading", { name: "New contact" });
  expect(chosen()).toBe("false");
  await press("Cancel");
  await waitFor(() => {
    expect(chosen()).toBe("true");
  });
  await choose(/Corner shop/);
});

test("asks before it discards", async () => {
  const { fake, view, press, type, value, choose } = await open("edit", 900);
  const { ctx } = fake;
  // Back without a change asks nothing.
  ctx.navigate(route("ada.vcf"), { replace: true });
  await waitFor(() => {
    expect(view.queryByRole("form")).toBeNull();
  });
  await press("Edit");
  await type("Notes", "Kept");
  ctx.navigate(route("ada.vcf"), { replace: true });
  await view.findByRole("dialog");
  expect(ctx.route.path).toBe(route("ada.vcf", "/edit"));
  await press("Keep editing");
  expect(value("Notes")).toBe("Kept");
  const leave = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(leave);
  expect(leave.defaultPrevented).toBe(true);
  ctx.window.close();
  await view.findByRole("dialog");
  await press("Keep editing");
  await settled();
  expect(ctx.signal.aborted).toBe(false);
  // Another contact beside the form asks too.
  await choose(/Corner shop/);
  await view.findByRole("dialog");
  await press("Discard");
  await view.findByRole("link", { name: "+1 202 555 0110" });
  expect(ctx.route.path).toBe(route("shop.vcf"));
  expect(fake.sent("PATCH")).toEqual([]);
});

test("a form that was open before a reload is not empty", async () => {
  for (const [start, behind] of [
    [route("ada.vcf", "/edit"), route("ada.vcf")],
    ["/new", "/"],
  ] as const) {
    const fake = new Fake({ "ada.vcf": ada }, start);
    const { view } = show(fake, 900);
    await view.findByRole("option", { name: /Ada/ });
    expect(view.queryByRole("form")).toBeNull();
    expect(fake.ctx.route.path).toBe(behind);
    cleanup();
  }
});

test("the end of the session clears the form", async () => {
  const { fake, container, press, type } = await open("edit");
  await type("Notes", "Private words");
  fake.ctx.window.close();
  await press("Discard");
  await settled();
  expect(container.innerHTML).not.toMatch(/Private words|Ada/);
});

test("starts in Private and names the audience", async () => {
  const { fake, container, view, press, type } = await open("new");
  const choice = (name: string) => view.getByRole("radio", { name });
  expect((choice("Private") as HTMLInputElement).checked).toBe(true);
  expect(view.getByText(/Only you see this contact in Stube/)).toBeTruthy();
  expect(view.getByText(/Whoever runs the server can reach/)).toBeTruthy();
  await sound(container);
  await fireEvent.click(choice("Household"));
  expect(
    view.getByText(/Everyone in your household except guests can see/),
  ).toBeTruthy();
  expect(view.queryByText(/Only you see this contact/)).toBeNull();
  await type("First name", "Cy");
  await press("Save");
  await view.findByRole("heading", { name: "Cy" });
  expect(fake.sent("POST")[0]?.body).toMatchObject({ book: shared });
  expect(fake.ctx.route.path).toBe(route("new.vcf"));

  // Whoever changes a contact sees where it is, and cannot choose there.
  await press("Edit");
  await view.findByRole("form");
  expect(view.queryByRole("radio")).toBeNull();
  expect(view.getByText("Household.")).toBeTruthy();
});

test("a guest has only the private book", async () => {
  const fake = new Fake({});
  fake.books = [{ id: own, kind: "private", name: "Private", contacts: 0 }];
  const { view, press } = show(fake);
  await view.findByText("No contacts yet");
  expect(view.queryByRole("group", { name: /Address books/ })).toBeNull();
  await press("New contact");
  await view.findByText(/Only you see this contact/);
  expect(view.queryByRole("radio")).toBeNull();
});
