import { cleanup, waitFor, within } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import type { Card } from "../src/api.ts";
import { loadTexts } from "../src/texts/index.ts";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import {
  ada,
  Fake,
  own,
  problem,
  shared,
  shop,
  show,
  sound,
  type Kept,
} from "./fake.ts";

afterEach(async () => {
  cleanup();
  await loadTexts("en");
  document.body.replaceChildren();
  await page.viewport(360, 740);
});

const keptAt = "2027-01-02T13:05:00Z";
const until = "2027-02-01T13:05:00Z";

/** Keeps a card as a deletion, and for a deleted contact takes it out of the book. */
function keep(
  fake: Fake,
  card: Card,
  reason: "deleted" | "replaced",
  id: string,
  book = shared,
) {
  if (reason === "deleted") fake.cards.delete(card.href);
  const row: Kept = {
    id,
    name: card.contact.name,
    reason,
    kept_at: keptAt,
    restorable_until: until,
    card,
  };
  fake.deletions.set(book, [...(fake.deletions.get(book) ?? []), row]);
  return row;
}

async function openRecent(
  fake: Fake,
  options: {
    book?: string;
    menu?: string;
    width?: number;
    before?: () => void;
  } = {},
) {
  const shown = show(fake, options.width);
  await waitFor(() => {
    expect(shown.view.getAllByRole("option").length).toBeGreaterThan(0);
  });
  const box = shown.view.getByRole("checkbox", {
    name: options.book ?? "Household",
  });
  box.focus();
  await userEvent.click(box, { button: "right" });
  const item = await shown.view.findByRole("menuitem", {
    name: options.menu ?? "Recently deleted",
  });
  options.before?.();
  await userEvent.click(item);
  const dialog = within(await shown.view.findByRole("dialog"));
  return { ...shown, box, dialog };
}

test("restores a deleted contact", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const card = fake.cards.get("shop.vcf");
  if (!card) throw new Error("no card");
  keep(fake, card, "deleted", "d1");
  const { view, dialog } = await openRecent(fake);
  await dialog.findByText("Corner shop");
  await userEvent.click(
    dialog.getByRole("button", { name: "Restore Corner shop" }),
  );
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(await view.findByRole("option", { name: /Corner shop/ })).toBeTruthy();
  expect(fake.ctx.calls.toast.at(-1)?.message).toBe("Contact restored");
  const [post] = fake.sent("POST");
  expect(post?.url).toBe("/api/contacts/v1/books/0000/deletions/d1/restore");
  expect(post?.key).toBeTruthy();
});

test("says which version a row is", async () => {
  const fake = new Fake(
    { "ada.vcf": ada, "shop.vcf": shop },
    "/",
    "en-GB",
    "Europe/Berlin",
  );
  const shopCard = fake.cards.get("shop.vcf");
  const adaCard = fake.cards.get("ada.vcf");
  if (!shopCard || !adaCard) throw new Error("no cards");
  keep(fake, shopCard, "deleted", "d1");
  keep(fake, adaCard, "replaced", "d2");
  const { dialog } = await openRecent(fake);
  await dialog.findByText("Deleted on 2 January. Until 1 February.");
  await dialog.findByText(
    "Version before the change on 2 January, 14:05. Until 1 February.",
  );
});

test("asks before it replaces the current version", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const card = fake.cards.get("ada.vcf");
  if (!card) throw new Error("no card");
  keep(fake, card, "replaced", "d1");
  const { view, dialog } = await openRecent(fake);
  const restore = await dialog.findByRole("button", {
    name: "Restore Dr. Ada Example",
  });
  await userEvent.click(restore);
  const question = within(
    await view.findByRole("dialog", {
      name: "Restore the earlier version of “Dr. Ada Example”?",
    }),
  );
  question.getByText(
    "If the contact is still there, this replaces its current version. The current version is kept in Recently deleted.",
  );
  expect(fake.sent("POST")).toEqual([]);
  await userEvent.click(question.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(view.getAllByRole("dialog")).toHaveLength(1);
  });
  expect(document.activeElement).toBe(restore);
  await userEvent.click(restore);
  await userEvent.click(
    await view.findByRole("button", { name: "Restore earlier version" }),
  );
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(fake.sent("POST")).toHaveLength(1);
  expect(fake.sent("POST")[0]?.url).toBe(
    "/api/contacts/v1/books/0000/deletions/d1/restore",
  );
});

test("says when it is too late", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const card = fake.cards.get("shop.vcf");
  if (!card) throw new Error("no card");
  keep(fake, card, "deleted", "d1");
  const { dialog } = await openRecent(fake);
  fake.next.push(() =>
    problem(404, "Not found", { type: "urn:stube:problem:not-found" }),
  );
  await userEvent.click(
    await dialog.findByRole("button", { name: "Restore Corner shop" }),
  );
  expect((await dialog.findByRole("alert")).textContent).toBe(
    "“Corner shop” cannot be restored any more.",
  );
  expect(
    dialog.queryByRole("button", { name: "Restore Corner shop" }),
  ).toBeNull();
  dialog.getByRole("button", { name: "Close" });
});

test("says when the address book is full", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const card = fake.cards.get("shop.vcf");
  if (!card) throw new Error("no card");
  keep(fake, card, "deleted", "d1");
  const { dialog } = await openRecent(fake);
  fake.next.push(() =>
    problem(507, "No room", {
      type: "urn:stube:problem:insufficient-storage",
    }),
  );
  await userEvent.click(
    await dialog.findByRole("button", { name: "Restore Corner shop" }),
  );
  expect((await dialog.findByRole("alert")).textContent).toBe(
    "Household is full. Delete a contact there before you restore one.",
  );
  dialog.getByRole("button", { name: "Restore Corner shop" });
});

test("says when a contact cannot be read", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const card = fake.cards.get("shop.vcf");
  if (!card) throw new Error("no card");
  keep(fake, card, "deleted", "d1");
  const { dialog } = await openRecent(fake);
  fake.next.push(() =>
    problem(409, "Unreadable contact", {
      type: "urn:stube:problem:contacts:unreadable",
    }),
  );
  await userEvent.click(
    await dialog.findByRole("button", { name: "Restore Corner shop" }),
  );
  expect((await dialog.findByRole("alert")).textContent).toBe(
    "“Corner shop” cannot be read, so it cannot be restored.",
  );
  dialog.getByRole("button", { name: "Restore Corner shop" });
});

test("says when access ended", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const card = fake.cards.get("shop.vcf");
  if (!card) throw new Error("no card");
  keep(fake, card, "deleted", "d1");
  const { view, dialog } = await openRecent(fake);
  fake.next.push(() =>
    problem(403, "Access revoked", { type: "urn:stube:problem:forbidden" }),
  );
  await userEvent.click(
    await dialog.findByRole("button", { name: "Restore Corner shop" }),
  );
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  await view.findByText("Access revoked");
});

test("restores once after a lost answer", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const card = fake.cards.get("shop.vcf");
  if (!card) throw new Error("no card");
  keep(fake, card, "deleted", "d1");
  const { view, dialog } = await openRecent(fake);
  fake.next.push(() => Promise.reject(new Error("lost")));
  await userEvent.click(
    await dialog.findByRole("button", { name: "Restore Corner shop" }),
  );
  await dialog.findByText(/not known whether it was restored/);
  await userEvent.click(
    dialog.getByRole("button", { name: "Restore Corner shop" }),
  );
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  const sent = fake.sent("POST");
  expect(sent).toHaveLength(2);
  expect(sent[0]?.key).toBeTruthy();
  expect(sent[1]?.key).toBe(sent[0]?.key);
});

test("offers nothing where you can only see", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const book = fake.books[0];
  if (!book) throw new Error("no book");
  book.can_change = false;
  const { view } = show(fake);
  await view.findByRole("option", { name: /Ada/ });
  const box = view.getByRole("checkbox", { name: "Household" });
  box.focus();
  await userEvent.click(box, { button: "right" });
  await view.findByRole("menuitem", { name: "Save Household as a file" });
  expect(view.queryByRole("menuitem", { name: "Recently deleted" })).toBeNull();
  await userEvent.keyboard("{Escape}");
  const writable = view.getByRole("checkbox", { name: "Private" });
  writable.focus();
  await userEvent.click(writable, { button: "right" });
  await view.findByRole("menuitem", { name: "Recently deleted" });
});

test("shows the next page", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  fake.deletionPageSize = 1;
  const shopCard = fake.cards.get("shop.vcf");
  const adaCard = fake.cards.get("ada.vcf");
  if (!shopCard || !adaCard) throw new Error("no cards");
  keep(fake, shopCard, "deleted", "d1");
  keep(fake, adaCard, "replaced", "d2");
  const { dialog } = await openRecent(fake);
  await dialog.findByRole("button", { name: "Restore Corner shop" });
  expect(dialog.queryByText("Dr. Ada Example")).toBeNull();
  await userEvent.click(dialog.getByRole("button", { name: "Show more" }));
  await dialog.findByRole("button", { name: "Restore Dr. Ada Example" });
  expect(dialog.queryByRole("button", { name: "Show more" })).toBeNull();
});

test("shows loading, an empty list and a failure with retry", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  let answer: (response: Response) => void = () => undefined;
  const { dialog, view } = await openRecent(fake, {
    before: () => {
      fake.next.push(
        () =>
          new Promise<Response>((resolve) => {
            answer = resolve;
          }),
      );
    },
  });
  await dialog.findByRole("progressbar", { name: "Loading" });
  answer(Response.json({ items: [], next_cursor: null }));
  await dialog.findByText(
    "Nothing was deleted or replaced in this address book in the last 30 days.",
  );
  await userEvent.click(dialog.getByRole("button", { name: "Close" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });

  const box = view.getByRole("checkbox", { name: "Household" });
  box.focus();
  await userEvent.click(box, { button: "right" });
  fake.next.push(() =>
    problem(500, "Broken", { type: "urn:stube:problem:internal" }),
  );
  await userEvent.click(
    await view.findByRole("menuitem", { name: "Recently deleted" }),
  );
  const again = within(await view.findByRole("dialog"));
  expect((await again.findByRole("alert")).textContent).toBe(
    "Could not load what was deleted from this address book.",
  );
  await userEvent.click(again.getByRole("button", { name: "Try again" }));
  await again.findByText(
    "Nothing was deleted or replaced in this address book in the last 30 days.",
  );
});

test("opens at 360 pixels, passes axe and returns focus after closing", async () => {
  const fake = new Fake(
    { "ada.vcf": ada, "shop.vcf": shop },
    "/",
    "en-GB",
    "Europe/Berlin",
  );
  const shopCard = fake.cards.get("shop.vcf");
  const adaCard = fake.cards.get("ada.vcf");
  if (!shopCard || !adaCard) throw new Error("no cards");
  keep(fake, shopCard, "deleted", "d1");
  keep(fake, adaCard, "replaced", "d2");
  const { container, view, box, dialog } = await openRecent(fake);
  await dialog.findByText("Deleted on 2 January. Until 1 February.");
  await dialog.findByText(
    "Version before the change on 2 January, 14:05. Until 1 February.",
  );
  await sound(container);
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(360);
  await userEvent.click(dialog.getByRole("button", { name: "Close" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  await waitFor(() => {
    expect(document.activeElement).toBe(box);
  });
  await sound(container);
});

test("says the menu and rows in German", async () => {
  await loadTexts("de");
  const fake = new Fake(
    { "ada.vcf": ada, "shop.vcf": shop },
    "/",
    "de",
    "Europe/Berlin",
  );
  const shopCard = fake.cards.get("shop.vcf");
  const adaCard = fake.cards.get("ada.vcf");
  if (!shopCard || !adaCard) throw new Error("no cards");
  keep(fake, shopCard, "deleted", "d1");
  keep(fake, adaCard, "replaced", "d2");
  const { container, dialog } = await openRecent(fake, {
    book: "Haushalt",
    menu: "Zuletzt gelöscht",
  });
  await dialog.findByText("Gelöscht am 2. Januar. Bis 1. Februar.");
  await dialog.findByText(
    "Fassung vor der Änderung am 2. Januar, 14:05. Bis 1. Februar.",
  );
  await sound(container);
});

test("speaks formally in German", () => {
  expect(deFormal.recent.deleted("2. Januar", "1. Februar")).toBe(
    de.recent.deleted("2. Januar", "1. Februar"),
  );
  expect(deFormal.recent.full("Haushalt")).toBe(
    "In Haushalt ist kein Platz mehr. Löschen Sie dort einen Kontakt, bevor Sie einen wiederherstellen.",
  );
  expect(deFormal.recent.signedOut).toBe(
    "Sie sind abgemeldet. Laden Sie die Seite neu und melden Sie sich wieder an.",
  );
  expect(deFormal.recent.unknown).toContain("Versuchen Sie es noch einmal");
});

test("only one deleted contact in a private book is offered too", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const card = fake.cards.get("ada.vcf");
  if (!card) throw new Error("no card");
  keep(fake, card, "deleted", "d1", own);
  const { dialog } = await openRecent(fake, { book: "Private" });
  await dialog.findByText("Dr. Ada Example");
});

test("is in the page's menu with two address books", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const card = fake.cards.get("shop.vcf");
  const own = fake.books.find(({ kind }) => kind === "private");
  if (!card || !own) throw new Error("no card or book");
  own.can_change = false;
  keep(fake, card, "deleted", "d1");
  const { view } = show(fake);
  await view.findByRole("option", { name: /Ada/ });
  // What comes back is shown, also in an address book that was hidden.
  await userEvent.click(view.getByRole("checkbox", { name: "Household" }));
  await waitFor(() => {
    expect(view.queryByRole("option", { name: /Ada/ })).toBeNull();
  });
  await userEvent.click(view.getByRole("button", { name: "More actions" }));
  await view.findByRole("menuitem", { name: "Recently deleted in Household" });
  expect(
    view.queryByRole("menuitem", { name: "Recently deleted in Private" }),
  ).toBeNull();
  await userEvent.click(
    view.getByRole("menuitem", { name: "Recently deleted in Household" }),
  );
  await userEvent.click(
    await view.findByRole("button", { name: "Restore Corner shop" }),
  );
  await view.findByRole("option", { name: /Corner shop/ });
});

test("does not call a contact unreadable while the first try still runs", async () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const card = fake.cards.get("shop.vcf");
  if (!card) throw new Error("no card");
  keep(fake, card, "deleted", "d1");
  const { view, dialog } = await openRecent(fake);
  const restore = () =>
    userEvent.click(
      dialog.getByRole("button", { name: "Restore Corner shop" }),
    );
  await dialog.findByRole("button", { name: "Restore Corner shop" });
  fake.next.push(() => Promise.reject(new Error("lost")));
  await restore();
  await dialog.findByText(/not known whether it was restored/);
  // The gateway answers so while it still works on a request with the same key.
  fake.next.push(() =>
    problem(409, "Conflict", { type: "urn:stube:problem:conflict" }),
  );
  await restore();
  await waitFor(() => {
    expect(fake.sent("POST")).toHaveLength(2);
  });
  await waitFor(() => {
    expect(dialog.getByRole("alert").textContent).toContain(
      "not known whether it was restored",
    );
  });
  expect(dialog.queryByText(/cannot be read/)).toBeNull();
  await restore();
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  await view.findByRole("option", { name: /Corner shop/ });
  const keys = fake.sent("POST").map(({ key }) => key);
  expect(new Set(keys).size).toBe(1);
});
