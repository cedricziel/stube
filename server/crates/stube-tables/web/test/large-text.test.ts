import { cleanup, render, within } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { afterEach, beforeEach, expect, test } from "vitest";
import "../../../../../web/packages/tokens/dist/fonts.css";
import { largeText } from "../../../../../web/packages/ui/test/large-text.ts";
import Root from "../src/Root.svelte";
import { loadTexts } from "../src/texts/index.ts";
import { drill, Fake, inventory, tableId } from "./fake.ts";

beforeEach(async () => {
  document.body.style.margin = "0";
  document.documentElement.lang = "de";
  await document.fonts.load('650 14px "Atkinson Hyperlegible Next"');
});
afterEach(async () => {
  cleanup();
  const root = document.documentElement;
  root.style.removeProperty("--text-scale");
  root.style.fontSize = "";
  root.lang = "";
  await loadTexts("en");
  await page.viewport(360, 740);
});

/** A window, by default a phone of 320 pixels, whose browser shows text at `scale`. */
async function open(scale: number, route = "/", width = 320) {
  await page.viewport(width, 640);
  document.documentElement.style.fontSize = `${String(16 * scale)}px`;
  largeText(scale);
  await loadTexts("de");
  const fake = new Fake();
  fake.tables = [{ ...inventory, title: "Vorratskammer im Keller" }];
  fake.rows.set(tableId, [drill]);
  const ctx = fake.context(route, "de");
  return within(render(Root, { ctx }).container);
}
const box = (item: Element) => item.getBoundingClientRect();
const fits = () => {
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(320);
};

test.each([1, 1.5, 2])("a_listed_table_fits_a_phone at %s", async (scale) => {
  const view = await open(scale);
  const name = await view.findByText("Vorratskammer im Keller");
  const role = view.getByText("Eigene Tabelle");
  expect(box(role).right).toBeLessThanOrEqual(304);
  expect(box(name).right).toBeLessThanOrEqual(304);
  if (scale > 1)
    expect(box(role).top).toBeGreaterThanOrEqual(box(name).bottom - 1);
  fits();
});

test.each([1, 2])("an_open_table_starts_with_its_rows at %s", async (scale) => {
  const view = await open(scale, `/table/${tableId}`);
  const add = await view.findByRole("button", { name: "Neue Zeile" });
  const more = view.getByRole("button", { name: "Weitere Aktionen" });
  expect(box(more).top).toBeLessThan(box(add).bottom);
  expect(box(more).right).toBeLessThanOrEqual(310);
  // Only the way back and what is done often are on the page.
  const head = add.closest("header") ?? document.body;
  expect(
    within(head)
      .getAllByRole("button")
      .map((button) => button.textContent.trim() || button.ariaLabel),
  ).toEqual(["Alle Tabellen", "Spalten", "Neue Zeile", "Weitere Aktionen"]);
  await userEvent.click(more);
  const menu = await view.findByRole("menu");
  expect(box(menu).left).toBeGreaterThanOrEqual(0);
  expect(box(menu).right).toBeLessThanOrEqual(320);
  expect(box(menu).top).toBeGreaterThanOrEqual(0);
  expect(box(menu).bottom).toBeLessThanOrEqual(640);
  fits();
});

test.each([1, 1.5, 2])(
  "the_filter_keeps_its_parts_apart at %s",
  async (scale) => {
    const view = await open(scale, `/table/${tableId}`, 740);
    await view.findByRole("button", { name: "Neue Zeile" });
    const toggle = view.queryByRole("button", {
      name: "Filtern und sortieren",
    });
    // Only text of the usual size leaves room for all of it.
    expect(toggle !== null).toBe(scale > 1);
    if (toggle) await userEvent.click(toggle);
    const clear = await view.findByRole("button", { name: "Filter entfernen" });
    const parts = [
      view.getByRole("combobox", { name: "Spalte filtern" }),
      view.getByLabelText("Gesuchter Wert"),
      clear,
    ].map(box);
    for (const [n, a] of parts.entries()) {
      expect(a.right).toBeLessThanOrEqual(740);
      for (const b of parts.slice(n + 1))
        expect(a.right <= b.left || a.bottom <= b.top).toBe(true);
    }
    // At the usual size they stay on one line.
    if (scale === 1) expect(new Set(parts.map((p) => p.bottom)).size).toBe(1);
  },
);
