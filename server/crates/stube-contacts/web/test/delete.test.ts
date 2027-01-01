import { cleanup, fireEvent, waitFor } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import { en } from "../src/texts/en.ts";
import { ada, Fake, problem, route, shop, show, sound } from "./fake.ts";

afterEach(() => {
  cleanup();
  document.body.replaceChildren();
});

async function ask() {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  const shown = show(fake);
  await shown.choose(/Ada/);
  await shown.remove();
  await shown.view.findByRole("dialog");
  return { fake, ...shown };
}

test("asks before deleting", async () => {
  const { fake, container, view, press, remove } = await ask();
  expect(view.getByRole("dialog").textContent).toMatch(
    /Delete “Dr. Ada Example”.*everyone in the household/s,
  );
  await sound(container);
  await press("Cancel");
  expect(fake.sent("DELETE")).toEqual([]);
  // Back on the button that the question came from.
  await waitFor(() => {
    expect(document.activeElement?.getAttribute("aria-label")).toBe(
      "Actions for Dr. Ada Example",
    );
  });
  expect(view.queryByRole("button", { name: "Delete" })).toBeNull();
  await remove();
  await press("Delete contact");
  await waitFor(() => {
    expect(view.queryByRole("option", { name: /Ada/ })).toBeNull();
    expect(document.activeElement?.getAttribute("role")).toBe("listbox");
  });
  expect(fake.cards.has("ada.vcf")).toBe(false);
  expect(fake.ctx.route.path).toBe("/");
  expect(fake.ctx.calls.navigate.at(-1)?.replace).toBe(true);
  expect(fake.ctx.calls.toast[0]?.message).toBe("Contact deleted");
});

test("deletes once after a lost answer", async () => {
  const { fake, view, press } = await ask();
  fake.next.push(() => Promise.reject(new Error("lost")));
  await press("Delete contact");
  await view.findByText(/not known whether it was deleted/);
  await press("Delete contact");
  await waitFor(() => {
    expect(fake.ctx.route.path).toBe("/");
  });
  const [first, second] = fake.sent("DELETE");
  expect(first?.key).toBeTruthy();
  expect(second).toEqual(first);
});

test("keeps a contact that someone changed", async () => {
  const { fake, view, press } = await ask();
  fake.put("ada.vcf", { ...ada, company: "New Works" });
  await press("Delete contact");
  await view.findByText(/so it was not deleted/);
  await view.findByText("Engineer · New Works");
  expect(fake.cards.has("ada.vcf")).toBe(true);
});

test("back does not hide a running deletion", async () => {
  const { fake, view, press, remove } = await ask();
  const { ctx } = fake;
  // Before it is sent, Back closes the question.
  ctx.navigate("/", { replace: true });
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(ctx.route.path).toBe(route("ada.vcf"));
  await remove();
  let answer: (response: Response) => void = () => undefined;
  fake.next.push(() => new Promise((resolve) => (answer = resolve)));
  await press("Delete contact");
  ctx.navigate("/", { replace: true });
  expect(ctx.route.path).toBe(route("ada.vcf"));
  await fireEvent.keyDown(view.getByRole("dialog"), { key: "Escape" });
  expect(view.getByRole("dialog")).toBeTruthy();
  answer(problem(403, "Access revoked"));
  await view.findByText("Access revoked");
});

test("says that a deleted contact can come back for 30 days", async () => {
  const { view } = await ask();
  expect(view.getByRole("dialog").textContent).toContain(
    "It can be brought back for 30 days.",
  );
  const english = "It can be brought back for 30 days.";
  const german = "Der Kontakt lässt sich 30 Tage lang zurückholen.";
  const languages = [
    [en.deleteContact, english],
    [de.deleteContact, german],
    [deFormal.deleteContact, german],
  ] as const;
  for (const [said, sentence] of languages) {
    for (const description of [said.you, said.people, said.household]) {
      expect(description).toContain(sentence);
    }
  }
});
