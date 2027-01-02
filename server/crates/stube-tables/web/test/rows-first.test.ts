import { cleanup, render, waitFor, within } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { afterEach, beforeEach, expect, test } from "vitest";
import "../../../../../web/packages/tokens/dist/fonts.css";
import "../../../../../web/packages/tokens/dist/tokens.css";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { largeText } from "../../../../../web/packages/ui/test/large-text.ts";
import Root from "../src/Root.svelte";
import { loadTexts } from "../src/texts/index.ts";
import {
  drill,
  Fake,
  insuredField,
  inventory,
  nameField,
  priceField,
  tableId,
} from "./fake.ts";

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

async function open(width: number, scale = 1, rows = [drill]) {
  await page.viewport(width, 640);
  document.documentElement.style.fontSize = `${String(16 * scale)}px`;
  largeText(scale);
  await loadTexts("de");
  const fake = new Fake();
  fake.tables = [{ ...inventory, title: "Vorratskammer im Keller" }];
  fake.rows.set(tableId, rows);
  const ctx = fake.context(`/table/${tableId}`, "de");
  const { container } = render(Root, { ctx });
  const view = within(container);
  await view.findByRole("button", { name: "Neue Zeile" });
  const asked = () =>
    fake.sent.filter(({ path }) => path.endsWith("/rows")).at(-1)?.search;
  return { view, container, asked, fake };
}
type View = Awaited<ReturnType<typeof open>>["view"];

const TOGGLE = { name: "Filtern und sortieren" };
const box = (item: Element) => item.getBoundingClientRect();
const fits = () => {
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(innerWidth);
};
async function choose(view: View, label: string, option: string) {
  await userEvent.click(view.getByRole("combobox", { name: label }));
  await userEvent.click(view.getByRole("option", { name: option }));
}

test("a_phone_shows_rows_before_anything_is_asked", async () => {
  const { view, container } = await open(320);
  const row = await view.findByText("Drill");
  // Beside it on the screen are the title of the window and the bar at the bottom.
  expect(box(row).bottom).toBeLessThan(330);
  expect(view.queryByRole("search")).toBeNull();
  expect(view.getByRole("button", TOGGLE).getAttribute("aria-expanded")).toBe(
    "false",
  );
  expect(await axeViolations(container)).toEqual([]);
  fits();
});

test.each([1, 2])(
  "a_phone_says_what_is_filtered_and_sorted at %s",
  async (scale) => {
    const { view, container, asked } = await open(320, scale);
    await view.findByText("Drill");
    const toggle = view.getByRole("button", TOGGLE);
    await userEvent.click(toggle);
    await choose(view, "Spalte filtern", "Price");
    await userEvent.fill(view.getByLabelText("Gesuchter Wert"), "12,3");
    await choose(view, "Sortieren nach", "Name");
    await choose(view, "Reihenfolge", "Absteigend");
    await userEvent.click(toggle);
    expect(view.queryByRole("search")).toBeNull();

    const filter = await view.findByRole("button", {
      name: "Price: 12,3, Filter entfernen",
    });
    const sort = view.getByRole("button", {
      name: "Sortiert nach Name, absteigend, Sortierung entfernen",
    });
    for (const chip of [filter, sort]) {
      expect(box(chip).right).toBeLessThanOrEqual(310);
      expect(box(chip).height).toBeGreaterThanOrEqual(36);
    }
    expect(await axeViolations(container)).toEqual([]);
    fits();

    await userEvent.click(filter);
    await waitFor(() => {
      expect(asked()?.get("filter_field")).toBeNull();
    });
    expect(asked()?.get("sort_field")).toBe(nameField);
    expect(filter.isConnected).toBe(false);
    expect(document.activeElement).toBe(toggle);
    await userEvent.click(sort);
    await waitFor(() => {
      expect(asked()?.get("sort_field")).toBeNull();
    });
    expect(document.activeElement).toBe(toggle);
  },
);

test("a_filter_that_finds_nothing_does_not_call_the_table_empty", async () => {
  const { view, fake } = await open(320);
  await view.findByText("Drill");
  fake.rows.set(tableId, []);
  await userEvent.click(view.getByRole("button", TOGGLE));
  await choose(view, "Spalte filtern", "Name");
  await userEvent.fill(view.getByLabelText("Gesuchter Wert"), "Säge");
  await view.findByText("Keine passenden Zeilen");
  expect(view.queryByText("Noch keine Zeilen")).toBeNull();
});

test("a_yes_or_no_is_named_as_in_the_rows", async () => {
  const { view, asked } = await open(320);
  await view.findByText("Drill");
  await userEvent.click(view.getByRole("button", TOGGLE));
  await choose(view, "Spalte filtern", "Insured");
  await userEvent.fill(view.getByLabelText("Gesuchter Wert"), "ja");
  await view.findByRole("button", { name: "Insured: Ja, Filter entfernen" });
  expect(asked()?.get("filter_field")).toBe(insuredField);
});

test("a_wide_window_keeps_the_filter_in_sight_on_one_line", async () => {
  const { view, asked } = await open(1100);
  await view.findByText("Drill");
  expect(view.queryByRole("button", TOGGLE)).toBeNull();
  const parts = [
    view.getByRole("combobox", { name: "Spalte filtern" }),
    view.getByLabelText("Gesuchter Wert"),
    view.getByRole("button", { name: "Filter entfernen" }),
  ].map(box);
  expect(new Set(parts.map((part) => part.bottom)).size).toBe(1);
  // The headings sort here, and stay where the pointer is.
  const heading = view.getByRole("button", { name: "Price" });
  const { top } = box(heading);
  await userEvent.click(heading);
  await waitFor(() => {
    expect(asked()?.get("sort_field")).toBe(priceField);
  });
  expect(box(heading).top).toBe(top);
  const arrow = () => heading.querySelector("use")?.getAttribute("href");
  expect(arrow()).toMatch(/chevron-up$/);
  await userEvent.click(heading);
  await waitFor(() => {
    expect(arrow()).toMatch(/chevron-down$/);
  });
});

test("the_filter_stays_set_when_the_window_gets_narrow", async () => {
  const { view } = await open(1100);
  await view.findByText("Drill");
  await choose(view, "Spalte filtern", "Name");
  await userEvent.fill(view.getByLabelText("Gesuchter Wert"), "Drill");
  await page.viewport(320, 640);
  await view.findByRole("button", { name: "Name: Drill, Filter entfernen" });
  expect(view.queryByRole("search")).toBeNull();
});

test.each([320, 1000])(
  "a_row_opens_at_its_first_value_and_anywhere_on_it at %s",
  async (width) => {
    const { view, container } = await open(width);
    const opener = await view.findByRole("button", {
      name: "Zeile Drill öffnen",
    });
    // The value itself, in place of a column with nothing but "Öffnen".
    expect(opener.textContent.trim()).toBe("Drill");
    expect(view.queryByRole("columnheader", { name: "Zeile" })).toBeNull();
    expect(view.queryByText("Öffnen")).toBeNull();
    expect(await axeViolations(container)).toEqual([]);
    fits();

    opener.focus();
    await userEvent.keyboard("{Enter}");
    const dialog = await view.findByRole("dialog");
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(dialog.isConnected && dialog.checkVisibility()).toBe(false);
    });

    // Another value of the row: below the first on a phone, beside it in a wide window.
    const other = view
      .getAllByText("12,30")
      .find((value) => value.checkVisibility());
    if (!other) throw new Error("no price");
    await userEvent.click(other);
    await view.findByRole("dialog");
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(document.activeElement).toBe(opener);
    });
  },
);

test("a_row_without_a_first_value_says_what_opens", async () => {
  const { view } = await open(320, 1, [
    {
      ...drill,
      cells: Object.fromEntries(
        Object.entries(drill.cells).filter(([field]) => field !== nameField),
      ),
    },
  ]);
  const opener = await view.findByRole("button", { name: /^Zeile .+ öffnen$/ });
  expect(opener.textContent.trim()).toMatch(/^Zeile .+ öffnen$/);
});
