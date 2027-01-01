import { cleanup, fireEvent, waitFor } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import type { Note, Report } from "../src/import.ts";
import { Fake, own, problem, shop, show, sound } from "./fake.ts";

afterEach(() => {
  cleanup();
  document.body.replaceChildren();
});

const counts = {
  added: 0,
  unchanged: 0,
  kept: 0,
  replaced: 0,
  left_out: 0,
  filled: 0,
  converted: 0,
};
const note = (line: number, name: string, reason: Note["reason"]): Note => ({
  line,
  name,
  reason,
});

/** An answer of the server, as `import_parity` in `contacts_import.rs` pins its shape. */
const report = (
  numbers: Partial<Report["counts"]>,
  lists: Partial<Omit<Report, "counts">> = {},
) => {
  const all: Report = {
    book: "stube:contacts:book:mine",
    dry_run: true,
    counts: { ...counts, ...numbers },
    left_out: [],
    filled: [],
    different: [],
    ...lists,
  };
  return () => Response.json(all);
};

const VCF = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Grace Example\r\nEND:VCARD\r\n";

/** The import with this file chosen, and the answers of the server from now on. */
async function start(
  answers: (() => Response | Promise<Response>)[],
  books?: Fake["books"],
) {
  const fake = new Fake({ "shop.vcf": shop });
  if (books) fake.books = books;
  const shown = show(fake);
  await shown.view.findByText("Corner shop");
  await shown.menu("Import contacts");
  const input =
    await shown.view.findByLabelText<HTMLInputElement>("Contacts file");
  const choose = async (text = VCF, name = "contacts.vcf") => {
    const file = new File([text], name, { type: "text/vcard" });
    const files = new DataTransfer();
    files.items.add(file);
    input.files = files.files;
    await fireEvent.change(input);
  };
  fake.next.push(...answers);
  const text = () => shown.container.textContent.replace(/\s+/g, " ");
  return { ...shown, fake, choose, text };
}

const asked = (fake: Fake) =>
  fake.sent("POST").map(({ url }) => url.replace("/api/contacts/v1", ""));

test("shows counts and reasons before importing", async () => {
  const { fake, container, view, choose, press, text } = await start([
    report(
      { added: 12, unchanged: 3, left_out: 2, filled: 1, converted: 5 },
      {
        left_out: [
          note(40, "Broken Example", "unreadable"),
          note(52, "", "no_name"),
        ],
        filled: [note(7, "Example Works", "from_company")],
      },
    ),
  ]);
  expect(fake.ctx.route.path).toBe("/import");
  const radios = view.getAllByRole<HTMLInputElement>("radio");
  expect(radios.map(({ checked }) => checked)).toEqual([true, false]);
  expect(radios[0]?.closest(".row")?.textContent).toMatch(
    /Private.*Only you see these contacts/s,
  );
  expect(radios[1]?.closest(".row")?.textContent).toMatch(
    /Household.*Everyone in your household except guests can see and change/s,
  );
  await sound(container);

  await choose();
  await view.findByText(/12 contacts will be added to Private/);
  expect(text()).toMatch(/3 are already there. 2 cannot be added./);
  expect(text()).toMatch(
    /Broken Example One of its lines cannot be read · line 40/,
  );
  expect(text()).toMatch(/Without a name It has no name.* · line 52/);
  expect(text()).toMatch(/Example Works From the company · line 7/);
  expect(text()).toMatch(/5 contacts in another version.*Every detail is kept/);
  expect(asked(fake)).toEqual(["/books/1111/import?dry_run=true"]);
  await sound(container);

  // Another address book is another question.
  fake.next.push(report({ added: 15 }));
  await fireEvent.click(view.getByRole("radio", { name: "Household" }));
  await view.findByText(/15 contacts will be added to Household/);
  expect(text()).toMatch(/Household\. Everyone in your household/);

  fake.next.push(report({ added: 15 }));
  await press("Add 15 contacts");
  await view.findByText(/15 contacts of this file are in Household now/);
  expect(asked(fake).slice(1)).toEqual([
    "/books/0000/import?dry_run=true",
    "/books/0000/import?",
  ]);
  await sound(container);
  const before = fake.sent("GET").length;
  await press("Show contacts");
  await view.findByText("Corner shop");
  expect(fake.ctx.route.path).toBe("/");
  await waitFor(() => {
    expect(fake.sent("GET").length).toBeGreaterThan(before);
  });
});

test("asks what to do with different contacts", async () => {
  const preview = report(
    { added: 1, kept: 2 },
    {
      different: [
        note(1, "Ada Example", "different"),
        note(9, "Grace Example", "different"),
      ],
    },
  );
  const { fake, container, view, choose, press, text } = await start([
    preview,
    report({ added: 1, replaced: 2 }),
  ]);
  await choose();
  await view.findByText(/2 contacts are already there with other details/);
  expect(text()).toMatch(/Ada Example.*Grace Example/);
  expect(
    view.getByLabelText<HTMLInputElement>("Keep what is in Stube").checked,
  ).toBe(true);
  expect(view.getByRole("button", { name: "Add 1 contact" })).toBeTruthy();
  await sound(container);
  await fireEvent.click(view.getByLabelText("Replace with the file"));
  await press("Add 1 and replace 2");
  await view.findByText(/3 contacts of this file are in Private now/);
  expect(text()).toMatch(/1 added.*2 replaced/);
  expect(asked(fake)).toEqual([
    "/books/1111/import?dry_run=true",
    "/books/1111/import?replace=true",
  ]);
});

test("retries the same import", async () => {
  const { fake, container, view, choose, press, text } = await start([
    report({ added: 1 }),
    () => Promise.reject(new Error("lost")),
    report({ unchanged: 1 }),
  ]);
  await choose();
  await press("Add 1 contact");
  await view.findByText(/not known whether.*not added twice/);
  // The file and the address book stay what they were.
  expect(
    view
      .getByRole<HTMLInputElement>("radio", { name: "Private" })
      .matches(":disabled"),
  ).toBe(true);
  expect(view.getByRole("button", { name: "Close" })).toBeTruthy();
  await sound(container);
  await press("Try again");
  await view.findByText(/1 contact of this file is in Private now/);
  expect(text()).toMatch(/0 added.*1 already there/);
  const [preview, first, second] = fake.sent("POST");
  expect(first?.url).toBe("/api/contacts/v1/books/1111/import?");
  expect(second?.url).toBe(first?.url);
  expect(second?.body).toBe(first?.body);
  expect(first?.body).toBe(preview?.body);
  expect(await (second?.body as Blob).text()).toBe(VCF);
});

test("says why a file is refused", async () => {
  const { fake, view, choose, press } = await start([
    () => problem(400),
    () => problem(413),
    () => problem(429),
    report({ added: 2 }),
    () => problem(507),
  ]);
  await choose("name,phone", "people.csv");
  await view.findByText(/not a contacts file/);
  await choose();
  await view.findByText(/at most 64 MiB and 10,000 contacts/);
  await choose();
  await view.findByText(/busy with other imports/);
  await press("Try again");
  await press("Add 2 contacts");
  await view.findByText(/more than fit. Nothing was added/);
  expect(view.queryByRole("button", { name: "Close" })).toBeNull();
  await press("Cancel");
  await view.findByText("Corner shop");
  expect(fake.ctx.route.path).toBe("/");
});

test("offers nothing when nothing can be added", async () => {
  const { view, choose } = await start([report({ unchanged: 4 })]);
  await choose();
  await view.findByText(/no new contact in this file.*4 are already there/i);
  expect(view.queryByRole("button", { name: /^Add/ })).toBeNull();
});

test("leaves nothing behind for a person without access", async () => {
  const { container, view, choose } = await start([() => problem(403)]);
  await choose();
  await view.findByText("Refused");
  expect(container.textContent).not.toContain("contacts.vcf");
});

test("a guest imports only into their own book", async () => {
  const { view, choose, text } = await start(
    [report({ added: 1 })],
    [{ id: own, kind: "private", name: "Private", contacts: 0 }],
  );
  expect(view.queryByRole("radio")).toBeNull();
  await choose();
  await view.findByText(/1 contact will be added to Private/);
  expect(text()).not.toMatch(/household/i);
});
