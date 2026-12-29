import { cleanup, waitFor } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import { ada, Fake, own, shared, shop, show, sound } from "./fake.ts";

afterEach(() => {
  cleanup();
  document.body.replaceChildren();
});

/** The page of Ada, who is in this book. */
async function open(book: string) {
  const fake = new Fake({ "shop.vcf": shop });
  fake.put("ada.vcf", ada, book);
  const shown = show(fake);
  await shown.choose(/Ada/);
  await shown.view.findByText("Ski hut");
  return { fake, ...shown };
}

test("says who gains and who loses sight on a move", async () => {
  const { fake, container, view, press } = await open(own);
  await press("Move to Household");
  const question = () => view.getByRole("dialog").textContent;
  expect(question()).toMatch(
    /Move “Dr. Ada Example” to Household\?.*Everyone in your household except guests will see and can change/s,
  );
  await sound(container);
  await press("Cancel");
  expect(fake.sent("POST")).toEqual([]);
  await press("Move to Household");
  await view.findByRole("dialog");
  await answer(view, "Move to Household");
  await view.findByText(/Everyone in your household except guests can see/);
  const [sent] = fake.sent("POST");
  expect(sent?.url).toBe(
    `/api/contacts/v1/cards/ada.vcf/move?book=${encodeURIComponent(own)}`,
  );
  expect(sent?.body).toEqual({ to: shared });
  expect(fake.ctx.route.path).toBe("/contact/0000/moved.vcf");
  expect(fake.ctx.calls.toast[0]?.message).toBe("Contact moved to Household");
  await sound(container);

  await press("Move to Private");
  expect(question()).toMatch(/others will no longer see this contact/);
  await answer(view, "Move to Private");
  await view.findByText(/Only you see this contact/);
  expect(fake.ctx.route.path).toBe("/contact/1111/moved.vcf");
});

/** Chooses the button in the question. */
async function answer(view: ReturnType<typeof show>["view"], name: string) {
  const buttons = [...view.getByRole("dialog").querySelectorAll("button")];
  buttons.find((button) => button.textContent.trim() === name)?.click();
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
}

test("moves once after a lost answer", async () => {
  const { fake, view, press } = await open(own);
  await press("Move to Household");
  fake.next.push(() => Promise.reject(new Error("lost")));
  const yes = () =>
    [...view.getByRole("dialog").querySelectorAll("button")].at(-1)?.click();
  yes();
  await view.findByText(/not known whether it was moved/);
  yes();
  await view.findByText(/Everyone in your household except guests can see/);
  const [first, second] = fake.sent("POST");
  expect(first?.key).toBeTruthy();
  expect(second).toEqual(first);
});

test("stays when the other book has the contact", async () => {
  const { fake, view, press } = await open(own);
  fake.put("same.vcf", ada, shared);
  await press("Move to Household");
  [...view.getByRole("dialog").querySelectorAll("button")].at(-1)?.click();
  await view.findByText(/Household already has this contact/);
  expect(fake.cards.get("ada.vcf")?.book).toBe(own);
});
