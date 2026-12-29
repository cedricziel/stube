import { cleanup, waitFor } from "@testing-library/svelte";
import { afterEach, expect, test, vi } from "vitest";
import { Fake, own, problem, shop, show } from "./fake.ts";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

async function open() {
  const fake = new Fake({ "shop.vcf": shop });
  const shown = show(fake);
  await shown.view.findByText("Corner shop");
  return { fake, ...shown };
}
const told = (fake: Fake) => fake.ctx.calls.toast.at(-1)?.message;

test("saves an address book as one file", async () => {
  const { fake, menu } = await open();
  const saved: (string | null)[] = [];
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
    this: HTMLAnchorElement,
  ) {
    saved.push(this.download, this.getAttribute("href"));
  });
  fake.pictures = (path) => path;
  fake.next.push(() => new Response("BEGIN:VCARD"));
  await menu("Save Private as a file");
  const path = "/api/contacts/v1/books/1111/export";
  await waitFor(() => {
    expect(saved).toEqual(["Private contacts.vcf", path]);
  });
  expect(fake.requests.at(-1)?.url).toBe(path);

  fake.next.push(() => problem(404));
  await menu("Save Household as a file");
  await waitFor(() => {
    expect(told(fake)).toMatch(/Household could not be saved.*any more/);
  });
  expect(saved).toHaveLength(2);
});

test("lets the app save the file", async () => {
  const { fake, menu } = await open();
  const asked: unknown[] = [];
  const answers = [
    () => Promise.resolve({ saved: true }),
    () => Promise.resolve({ saved: false }),
    () => Promise.reject(new Error("not savable")),
  ];
  Object.assign(fake.ctx.objects, {
    save: (id: unknown) => {
      asked.push(id);
      return answers.shift()?.();
    },
  });
  await menu("Save Private as a file");
  await waitFor(() => {
    expect(told(fake)).toBe("Private saved");
  });
  // Whoever cancels knows it.
  await menu("Save Private as a file");
  await menu("Save Private as a file");
  await waitFor(() => {
    expect(told(fake)).toMatch(/could not be saved.*update the app/);
  });
  expect(fake.ctx.calls.toast).toHaveLength(2);
  expect(asked).toEqual([own, own, own]);
});
