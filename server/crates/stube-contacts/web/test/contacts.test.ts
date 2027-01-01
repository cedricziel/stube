import { cleanup, fireEvent, waitFor } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import { callOf, initials, mailOf } from "../src/words.ts";
import {
  ada,
  Fake,
  own,
  person,
  route,
  shared,
  shop,
  show,
  sound,
} from "./fake.ts";

afterEach(() => {
  cleanup();
  document.body.replaceChildren();
});

test("shows every field of a contact", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const { container, view, choose, press } = show(fake);
  await choose(/Ada/);
  await view.findByText("Ski hut");
  const text = container.querySelector("article")?.innerText ?? "";
  for (const shown of [
    "Dr. Ada Example",
    "Engineer · Example Works",
    "Mobile",
    "+1 (202) 555-0100",
    "+1 202 555 0101",
    "+1 202 555 0102",
    "Choir",
    "ada@example.test",
    "work@example.test",
    "Home",
    "1 Example Street\nHouse B\nSpringfield, IL 62701\nUSA",
    "April 12",
    "Likes tea, not coffee.\nCall after 6.",
    "https://example.test/ada",
  ])
    expect(text).toContain(shown);
  const link = (name: string) =>
    view.getByRole("link", { name }).getAttribute("href");
  expect(link("+1 (202) 555-0100")).toBe("tel:%2B12025550100");
  expect(link("ada@example.test")).toBe("mailto:ada@example.test");
  // In a narrow window the contact takes the place of the list.
  expect(document.activeElement?.textContent).toContain("Ada");
  expect(view.queryByRole("listbox")).toBeNull();
  await sound(container);
  await press("Back to contacts");
  expect(fake.ctx.route.path).toBe("/");
  expect(fake.ctx.calls.navigate.at(-1)?.replace).toBe(true);
  expect(document.activeElement?.getAttribute("role")).toBe("listbox");
  await sound(container);
});

/** The route that a search result opens. */
const found = (id: string) => `/contact/stube:contacts:card:${id}`;

test("a search result opens the contact by its ID", async () => {
  const fake = new Fake({ "shop.vcf": shop }, found("ada"));
  fake.put("ada.vcf", ada, own);
  const { container, view, press } = show(fake, 900);
  await view.findByText("Ski hut");
  const option = await view.findByRole("option", { name: /Ada/ });
  await waitFor(() => {
    expect(option.getAttribute("aria-selected")).toBe("true");
  });
  // The address names nobody.
  expect(fake.ctx.route.path).toBe(found("ada"));
  await sound(container);
  await press("Edit");
  await press("Save");
  await view.findByText("Ski hut");
  expect(fake.cards.get("ada.vcf")?.book).toBe(own);
});

test("a_link_to_a_foreign_and_to_a_deleted_contact_say_the_same", async () => {
  const shown: string[] = [];
  // The server gives both the same answer.
  for (const id of ["foreign", "deleted"]) {
    const fake = new Fake({ "shop.vcf": shop }, found(id));
    const { container, view } = show(fake);
    await view.findByText("This contact is not in the address book any more.");
    await view.findByRole("option", { name: /Corner shop/ });
    expect(fake.ctx.route.path).toBe("/");
    shown.push(container.innerText);
    cleanup();
  }
  expect(shown[0]).toBe(shown[1]);
});

test("shows the list beside the contact in a wide window", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop }, route("ada.vcf"));
  const { container, view, choose } = show(fake, 900);
  await view.findByText("Ski hut");
  const option = await view.findByRole("option", { name: /Ada/ });
  expect(option.getAttribute("aria-selected")).toBe("true");
  expect(view.queryByRole("button", { name: "Back to contacts" })).toBeNull();
  await choose(/Corner shop/);
  await view.findByRole("link", { name: "+1 202 555 0110" });
  // Back leaves the app and does not go through every contact.
  expect(fake.ctx.calls.navigate).toEqual([
    { path: route("shop.vcf"), replace: true },
  ]);
  await sound(container);
});

test("a title does not decide the letter", async () => {
  const dora = person({ name: "Dora Sample" });
  const { view } = show(
    new Fake({ "dora.vcf": dora, "shop.vcf": shop, "ada.vcf": ada }),
  );
  await view.findByRole("option", { name: /Dora/ });
  const options = view.getAllByRole("option");
  expect(
    options.map((row) => row.querySelector(".letter")?.textContent),
  ).toEqual(["A", "C", "D"]);
  expect(options[0]?.textContent).toContain("Dr. Ada Example");
});

test("a website opens beside the app", async () => {
  const { view, choose } = show(new Fake({ "ada.vcf": ada }));
  await choose(/Ada/);
  const link = (name: string) => view.findByRole("link", { name });
  const site = await link("https://example.test/ada");
  expect([site.getAttribute("target"), site.getAttribute("rel")]).toEqual([
    "_blank",
    "noopener noreferrer",
  ]);
  expect((await link("ada@example.test")).hasAttribute("target")).toBe(false);
});

test("arrow keys only move in a narrow window", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const { view } = show(fake);
  const list = await view.findByRole("listbox");
  await fireEvent.keyDown(list, { key: "ArrowDown" });
  expect(fake.ctx.route.path).toBe("/");
  await fireEvent.keyDown(list, { key: "Enter" });
  expect(fake.ctx.route.path).toBe(route("shop.vcf"));
});

test("shows a picture and the initials when it does not load", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const { container, view, choose } = show(fake, 900);
  const option = await view.findByRole("option", { name: /Ada/ });
  expect(option.querySelector("img")?.src).toContain(
    `/api/contacts/v1/cards/ada.vcf/photo?book=${shared}&revision=r1`,
  );
  const other = view.getByRole("option", { name: /Corner/ });
  expect(other.querySelector("img")).toBeNull();
  expect(other.textContent).toContain("CS");
  fake.pictures = () => "data:image/png,broken";
  await choose(/Ada/);
  await waitFor(() => {
    expect(container.querySelector("article header")?.textContent).toMatch(
      /^\s*AE/,
    );
  });
  await sound(container);
});

test("names people without a picture by their initials", () => {
  for (const [name, letters] of [
    ["Dr. Ada Mary Example Jr.", "AE"],
    ["Corner shop", "CS"],
    ["Zoë", "Z"],
    ["A. B.", "AB"],
    ["(202) 555", "5"],
    ["…", ""],
  ] as const)
    expect(initials(name), name).toBe(letters);
});

test("calls and writes only to a clear address", () => {
  for (const [typed, link] of [
    ["+49 (0)30 555 0100", "tel:%2B49305550100"],
    ["030/555-0100 ext. 12", "tel:0305550100"],
    ["030/555 0100", "tel:0305550100"],
    ["*100#", "tel:*100%23"],
    ["030 555 0100, 030 555 0101", undefined],
    ["030 555 0100 / 030 555 0101", undefined],
    ["030 555 0100; 12", undefined],
    ["030 555 0100,,12", undefined],
    ["555-CALL", undefined],
    ["ask Ada", undefined],
  ] as const)
    expect(callOf(typed), typed).toBe(link);
  expect(mailOf("ada+home@example.test")).toBe(
    "mailto:ada%2Bhome@example.test",
  );
  expect(mailOf("ada@example.test?bcc=eve@example.test")).toBeUndefined();
});

test("says what it cannot read", async () => {
  const hidden = person({
    name: "Bo",
    phones: [{ id: 0, value: "", label: "work", readable: false }],
    unreadable: ["birthday"],
  });
  const { view, choose } = show(new Fake({ "bo.vcf": hidden }));
  await choose(/Bo/);
  expect(await view.findAllByText("Saved by another app")).toHaveLength(2);
  expect(view.getByText("Birthday")).toBeTruthy();
  expect(view.queryByRole("link")).toBeNull();
});

test("finds a contact by email", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const { container, view, type } = show(fake);
  await view.findByRole("option", { name: /Corner shop/ });
  await type(/Find by name/, "Work@example");
  await waitFor(() => {
    expect(view.queryByRole("option", { name: /Corner shop/ })).toBeNull();
  });
  expect(view.getByRole("option", { name: /Ada/ })).toBeTruthy();
  await type(/Find by name/, "nobody");
  await view.findByText("No matching contacts");
  await sound(container);
  await type(/Find by name/, "");
  await view.findByRole("option", { name: /Corner shop/ });
});

test("reads more contacts on the way down", async () => {
  const people = Object.fromEntries(
    Array.from({ length: 450 }, (_, n) => [
      `${String(n)}.vcf`,
      person({ name: `Person ${String(n).padStart(3, "0")}` }),
    ]),
  );
  const fake = new Fake(people);
  const { view } = show(fake);
  const list = await view.findByRole("listbox");
  expect(fake.requests).toHaveLength(1);
  for (const wanted of [400, 450]) {
    list.scrollTop = list.scrollHeight;
    await waitFor(() => {
      expect(view.getAllByRole("option")[0]?.getAttribute("aria-setsize")).toBe(
        String(wanted),
      );
    });
  }
  expect(fake.requests).toHaveLength(3);
});

test("clears details on denial", async () => {
  for (const status of [401, 403]) {
    const fake = new Fake({ "ada.vcf": ada });
    const { container, view, choose, type } = show(fake, 900);
    await type(/Find by name/, "ada");
    await choose(/Ada/);
    await view.findByText("Ski hut");
    fake.refuses = status;
    document.dispatchEvent(new Event("visibilitychange"));
    await view.findByRole("alert");
    expect(container.textContent).not.toContain("Ada");
    expect(container.textContent).not.toContain("555");
    expect(view.queryByRole("searchbox")).toBeNull();
    cleanup();
  }
});

test("a deleted contact leads back to the list", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const { view, choose } = show(fake);
  await view.findByRole("listbox");
  fake.cards.delete("ada.vcf");
  await choose(/Ada/);
  await view.findByText(/not in the address book any more/);
  expect(fake.ctx.route.path).toBe("/");
  await waitFor(() => {
    expect(view.queryByRole("option", { name: /Ada/ })).toBeNull();
  });
});

test("a failed refresh hides what it cannot confirm", async () => {
  const fake = new Fake({ "ada.vcf": ada });
  const { container, view, menu } = show(fake);
  await view.findByRole("listbox");
  fake.next.push(() => Promise.reject(new Error("offline")));
  await menu("Refresh");
  await view.findByRole("alert");
  expect(container.textContent).not.toContain("Ada");
});

test("connect_a_phone_opens_settings", async () => {
  const fake = new Fake({ "shop.vcf": shop });
  const { ctx } = fake;
  const { menu } = show(fake);
  await menu("Connect a phone");
  expect(ctx.calls.openModule).toEqual([
    { moduleId: "system:settings", path: "/app-passwords?connect=contacts" },
  ]);
  // A host that cannot open Settings says where to go instead.
  ctx.openModule = () => Promise.reject(new Error("unavailable"));
  await menu("Connect a phone");
  await waitFor(() => {
    expect(ctx.calls.toast[0]?.message).toContain("Settings on the web");
  });
  // At the window limit the desktop already said why.
  ctx.calls.toast.length = 0;
  ctx.openModule = () =>
    Promise.reject(new DOMException("limit", "QuotaExceededError"));
  await menu("Connect a phone");
  await Promise.resolve();
  expect(ctx.calls.toast).toEqual([]);
});

test("connect_a_phone_needs_access", async () => {
  const fake = new Fake({});
  fake.refuses = 403;
  const { view } = show(fake);
  await view.findByRole("alert");
  expect(view.queryByRole("button", { name: "More actions" })).toBeNull();
  expect(view.queryByText("Connect a phone")).toBeNull();
});

test("shows both books together or one", async () => {
  const fake = new Fake({ "shop.vcf": shop });
  fake.put("ada.vcf", ada, own);
  const { container, view, choose } = show(fake);
  const mine = await view.findByRole("option", { name: /Ada/ });
  const ours = view.getByRole("option", { name: /Corner shop/ });
  expect(mine.textContent).toContain("Private");
  expect(ours.textContent).not.toContain("Private");
  expect(view.getByText(/Only you see contacts marked/)).toBeTruthy();
  await sound(container);
  const toggle = (name: string) =>
    fireEvent.click(view.getByRole("checkbox", { name }));
  await toggle("Private");
  await waitFor(() => {
    expect(view.queryByRole("option", { name: /Ada/ })).toBeNull();
  });
  await view.findByText(/^Everyone in your household except guests sees/);
  await toggle("Private");
  await toggle("Household");
  await waitFor(() => {
    expect(view.queryByRole("option", { name: /Corner/ })).toBeNull();
  });
  await view.findByText("Only you see these contacts in Stube.");
  await toggle("Private");
  await view.findByText("No address book is chosen");
  await toggle("Private");
  await choose(/Ada/);
  expect(fake.ctx.route.path).toBe("/contact/1111/ada.vcf");
  await view.findByText(/Only you see this contact in Stube/);
});

test("a link from before private books opens the shared contact", async () => {
  const fake = new Fake({ "ada.vcf": ada }, "/contact/ada.vcf");
  const { view } = show(fake, 900);
  await view.findByText("Ski hut");
  const option = await view.findByRole("option", { name: /Ada/ });
  await waitFor(() => {
    expect(option.getAttribute("aria-selected")).toBe("true");
  });
});
