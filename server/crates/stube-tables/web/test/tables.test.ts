import {
  cleanup,
  fireEvent,
  render,
  waitFor,
  within,
} from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import Root from "../src/Root.svelte";
import { Fake, drill, inventory, nameField, tableId } from "./fake.ts";

afterEach(async () => {
  cleanup();
  await page.viewport(360, 740);
});

function open(fake: Fake, route = "/") {
  const ctx = fake.context(route);
  const result = render(Root, { ctx });
  return { ctx, container: result.container, view: within(result.container) };
}

test("web_inventory_schema_and_rows", async () => {
  await page.viewport(1100, 800);
  const fake = new Fake();
  const { ctx, container, view } = open(fake);
  await view.findByRole("heading", { name: "Tables" });
  await view.findByText("No tables yet");

  await fireEvent.click(view.getByRole("button", { name: "New table" }));
  const create = within(await view.findByRole("dialog"));
  await fireEvent.input(create.getByLabelText("Table name"), {
    target: { value: "Home Inventory" },
  });
  await fireEvent.click(create.getByRole("button", { name: "Create table" }));
  await view.findByRole("heading", { name: "Home Inventory" });
  const made = fake.tables[0];
  if (!made) throw new Error("table was not created");
  expect(made.title).toBe("Home Inventory");
  expect(ctx.calls.navigate.at(-1)?.path).toBe(`/table/${made.id}`);
  expect(
    fake.sent
      .find(
        ({ method, path }) =>
          method === "POST" && path === "/api/tables/v1/tables",
      )
      ?.headers.get("Idempotency-Key"),
  ).toBeTruthy();

  await fireEvent.click(view.getByRole("button", { name: "Rename table" }));
  let form = within(await view.findByRole("dialog"));
  await fireEvent.input(form.getByLabelText("Table name"), {
    target: { value: "Household Inventory" },
  });
  await fireEvent.click(form.getByRole("button", { name: "Save" }));
  await view.findByRole("heading", { name: "Household Inventory" });
  expect(
    fake.sent
      .find(
        ({ method, path }) =>
          method === "PATCH" && path === `/api/tables/v1/tables/${made.id}`,
      )
      ?.headers.get("If-Match"),
  ).toBe('"1"');

  for (const [name, kind] of [
    ["Name", "Text"],
    ["Price", "Decimal"],
    ["Bought", "Date"],
    ["Insured", "Boolean"],
  ] as const) {
    await fireEvent.click(view.getByRole("button", { name: "Add column" }));
    form = within(await view.findByRole("dialog"));
    await fireEvent.input(form.getByLabelText("Column name"), {
      target: { value: name },
    });
    await fireEvent.click(form.getByRole("combobox", { name: "Type" }));
    await fireEvent.click(view.getByRole("option", { name: kind }));
    await fireEvent.click(form.getByRole("button", { name: "Add" }));
    await view.findByRole("button", { name: `Rename ${name}` });
  }
  const saved = fake.tables[0];
  if (!saved) throw new Error("table was not saved");
  expect(saved.fields.map((field) => [field.name, field.kind])).toEqual([
    ["Name", "text"],
    ["Price", "decimal"],
    ["Bought", "date"],
    ["Insured", "boolean"],
  ]);
  const fieldIds = Object.fromEntries(
    saved.fields.map((field) => [field.name, field.id]),
  );

  await fireEvent.click(view.getByRole("button", { name: "New row" }));
  form = within(await view.findByRole("dialog"));
  await fireEvent.input(form.getByLabelText("Name"), {
    target: { value: "Drill" },
  });
  await fireEvent.input(form.getByLabelText("Price"), {
    target: { value: "12.30" },
  });
  await fireEvent.input(form.getByLabelText("Bought"), {
    target: { value: "2027-01-05" },
  });
  await fireEvent.click(form.getByLabelText("Insured"));
  await fireEvent.click(form.getByRole("button", { name: "Add row" }));
  await view.findByText("Drill");
  const added = fake.rows.get(made.id)?.[0];
  expect(added?.cells).toEqual({
    [fieldIds["Name"] ?? ""]: { kind: "text", value: "Drill" },
    [fieldIds["Price"] ?? ""]: { kind: "decimal", value: "12.30" },
    [fieldIds["Bought"] ?? ""]: { kind: "date", value: "2027-01-05" },
    [fieldIds["Insured"] ?? ""]: { kind: "boolean", value: true },
  });

  await fireEvent.click(view.getByRole("button", { name: "Rename Price" }));
  form = within(await view.findByRole("dialog"));
  await fireEvent.input(form.getByLabelText("Column name"), {
    target: { value: "Cost" },
  });
  await fireEvent.click(form.getByRole("button", { name: "Save" }));
  await view.findByRole("columnheader", { name: "Cost" });
  await waitFor(() => {
    expect(view.getAllByText("12.30").length).toBeGreaterThan(0);
  });

  await fireEvent.click(view.getByRole("button", { name: /^Open row Drill/ }));
  form = within(await view.findByRole("dialog"));
  expect(form.getByLabelText<HTMLInputElement>("Cost").value).toBe("12.30");
  await fireEvent.input(form.getByLabelText("Cost"), {
    target: { value: "15.50" },
  });
  await fireEvent.click(form.getByLabelText("Insured"));
  await fireEvent.click(form.getByRole("button", { name: "Save" }));
  await waitFor(() => {
    expect(view.getAllByText("15.50").length).toBeGreaterThan(0);
  });
  const edited = fake.rows.get(made.id)?.[0];
  expect(edited?.revision).toBe(2);
  expect(edited?.cells[fieldIds["Price"] ?? ""]).toEqual({
    kind: "decimal",
    value: "15.50",
  });
  expect(edited?.cells[fieldIds["Insured"] ?? ""]).toEqual({
    kind: "boolean",
    value: false,
  });
  const edit = fake.sent.find(
    ({ method, path }) => method === "PATCH" && path.includes("/rows/"),
  );
  expect(edit?.headers.get("If-Match")).toBe('"1"');
  expect(edit?.body).toEqual({
    cells: {
      [fieldIds["Price"] ?? ""]: { kind: "decimal", value: "15.50" },
      [fieldIds["Insured"] ?? ""]: { kind: "boolean", value: false },
    },
  });

  await fireEvent.click(view.getByRole("button", { name: /^Open row Drill/ }));
  form = within(await view.findByRole("dialog"));
  await fireEvent.click(form.getByRole("button", { name: "Delete row" }));
  expect(form.queryByText("Edit the values, then save.")).toBeNull();
  await fireEvent.click(form.getByRole("button", { name: "Delete" }));
  await waitFor(() => {
    expect(view.queryByText("15.50")).toBeNull();
  });
  expect(fake.rows.get(made.id)).toEqual([]);
  const removal = fake.sent.find(({ method }) => method === "DELETE");
  expect(removal?.headers.get("If-Match")).toBe('"2"');
  expect(removal?.headers.get("Idempotency-Key")).toBeTruthy();
  expect(await axeViolations(container)).toEqual([]);
});

test("web_rows_page_by_cursor_without_duplicates", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [
    drill,
    {
      ...drill,
      id: "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b21",
      cells: { [nameField]: { kind: "text", value: "Saw" } },
    },
  ]);
  fake.pageLimit = 1;
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByRole("heading", { name: "Inventory" });
  await view.findByText("Drill");
  await view.findByText("Saw");
  const pages = fake.sent.filter(
    ({ method, path }) =>
      method === "GET" && path === `/api/tables/v1/tables/${tableId}/rows`,
  );
  expect(pages).toHaveLength(2);
  expect(pages[0]?.search.get("cursor")).toBeNull();
  expect(pages[1]?.search.get("cursor")).toBe("1");
});

test("web_denial_and_reset_clear_cached_rows", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const { container, view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await fireEvent.click(view.getByRole("button", { name: /^Open row Drill/ }));
  const form = within(await view.findByRole("dialog"));
  fake.denied = 403;
  await fireEvent.input(form.getByLabelText("Price"), {
    target: { value: "99.00" },
  });
  await fireEvent.click(form.getByRole("button", { name: "Save" }));
  await view.findByText("Access revoked");
  expect(view.queryByText("Drill")).toBeNull();
  expect(container.textContent).not.toContain("12.30");
  expect(view.queryByRole("dialog")).toBeNull();
});

test("web_responsive_keyboard_navigation", async () => {
  await page.viewport(360, 740);
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const { container, view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  const header = (name: string) =>
    [...container.querySelectorAll("thead th")].find(
      (cell) => cell.textContent.trim() === name,
    );
  expect(header("Name")?.checkVisibility()).toBe(true);
  expect(header("Price")?.checkVisibility()).toBe(false);
  expect(await axeViolations(container)).toEqual([]);

  await page.viewport(1100, 800);
  expect(header("Price")?.checkVisibility()).toBe(true);
  const opener = view.getByRole("button", { name: /^Open row Drill/ });
  opener.focus();
  await userEvent.keyboard("{Enter}");
  const form = within(await view.findByRole("dialog"));
  await waitFor(() => {
    expect(document.activeElement).toBe(form.getByLabelText("Name"));
  });
  await userEvent.keyboard("{Escape}");
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(opener);
  });
});
