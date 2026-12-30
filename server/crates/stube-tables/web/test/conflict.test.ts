import {
  cleanup,
  fireEvent,
  render,
  waitFor,
  within,
} from "@testing-library/svelte";
import { page } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import Root from "../src/Root.svelte";
import {
  Fake,
  dateField,
  drill,
  inventory,
  nameField,
  priceField,
  problem,
  tableId,
} from "./fake.ts";

afterEach(async () => {
  cleanup();
  await page.viewport(360, 740);
});

function open(fake: Fake, route = "/") {
  const ctx = fake.context(route);
  const result = render(Root, { ctx });
  return { ctx, container: result.container, view: within(result.container) };
}

const revisionOf = (row: { revision: number }) => row.revision;

test("web_stale_edit_keeps_draft", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await fireEvent.click(view.getByRole("button", { name: /^Open row Drill/ }));
  const form = within(await view.findByRole("dialog"));
  await fireEvent.input(form.getByLabelText("Price"), {
    target: { value: "99.00" },
  });

  const stored = fake.rows.get(tableId)?.[0];
  if (!stored) throw new Error("row missing");
  fake.rows.set(tableId, [
    {
      ...stored,
      revision: revisionOf(stored) + 1,
      cells: {
        ...stored.cells,
        [nameField]: { kind: "text", value: "Cordless drill" },
        [priceField]: { kind: "decimal", value: "14.00" },
      },
    },
  ]);

  await fireEvent.click(form.getByRole("button", { name: "Save" }));
  await form.findByText(/changed this row/i);
  expect(form.getByLabelText<HTMLInputElement>("Price").value).toBe("99.00");
  const firstPatch = fake.sent
    .filter(({ method }) => method === "PATCH")
    .at(-1);
  expect(firstPatch?.headers.get("If-Match")).toBe('"1"');

  // Editing while reviewing the conflict is also kept when the newer row is loaded.
  await fireEvent.input(form.getByLabelText("Bought"), {
    target: { value: "2028-02-02" },
  });
  await fireEvent.click(form.getByRole("button", { name: "Reload" }));
  await waitFor(() => {
    expect(form.getByLabelText<HTMLInputElement>("Name").value).toBe(
      "Cordless drill",
    );
  });
  expect(form.getByLabelText<HTMLInputElement>("Price").value).toBe("99.00");
  expect(form.getByLabelText<HTMLInputElement>("Bought").value).toBe(
    "2028-02-02",
  );

  await fireEvent.click(form.getByRole("button", { name: "Save" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  const patches = fake.sent.filter(({ method }) => method === "PATCH");
  expect(patches).toHaveLength(2);
  const secondPatch = patches[1];
  expect(secondPatch?.headers.get("If-Match")).toBe('"2"');
  expect(secondPatch?.headers.get("Idempotency-Key")).not.toBe(
    firstPatch?.headers.get("Idempotency-Key"),
  );
  expect(secondPatch?.body).toEqual({
    cells: {
      [priceField]: { kind: "decimal", value: "99.00" },
      [dateField]: { kind: "date", value: "2028-02-02" },
    },
  });
  const updated = fake.rows.get(tableId)?.[0];
  expect(updated?.revision).toBe(3);
  expect(updated?.cells[nameField]).toEqual({
    kind: "text",
    value: "Cordless drill",
  });
  expect(updated?.cells[priceField]).toEqual({
    kind: "decimal",
    value: "99.00",
  });
});

test("web_stale_delete_keeps_draft_and_requires_reload", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await fireEvent.click(view.getByRole("button", { name: /^Open row Drill/ }));
  const form = within(await view.findByRole("dialog"));
  await fireEvent.input(form.getByLabelText("Price"), {
    target: { value: "77.00" },
  });

  const stored = fake.rows.get(tableId)?.[0];
  if (!stored) throw new Error("row missing");
  fake.rows.set(tableId, [
    {
      ...stored,
      revision: 2,
      cells: {
        ...stored.cells,
        [nameField]: { kind: "text", value: "Cordless drill" },
      },
    },
  ]);

  await fireEvent.click(form.getByRole("button", { name: "Delete row" }));
  await fireEvent.click(form.getByRole("button", { name: "Delete" }));
  await form.findByText(/changed this row/i);
  expect(form.getByLabelText<HTMLInputElement>("Price").value).toBe("77.00");

  const firstDelete = fake.sent
    .filter(({ method }) => method === "DELETE")
    .at(-1);
  expect(firstDelete?.headers.get("If-Match")).toBe('"1"');

  await fireEvent.click(form.getByRole("button", { name: "Reload" }));
  await waitFor(() => {
    expect(form.getByLabelText<HTMLInputElement>("Name").value).toBe(
      "Cordless drill",
    );
  });
  expect(form.getByLabelText<HTMLInputElement>("Price").value).toBe("77.00");

  await fireEvent.click(form.getByRole("button", { name: "Delete row" }));
  await fireEvent.click(form.getByRole("button", { name: "Delete" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  const deletes = fake.sent.filter(({ method }) => method === "DELETE");
  expect(deletes).toHaveLength(2);
  expect(deletes[1]?.headers.get("If-Match")).toBe('"2"');
  expect(deletes[1]?.headers.get("Idempotency-Key")).not.toBe(
    firstDelete?.headers.get("Idempotency-Key"),
  );
  expect(fake.rows.get(tableId)).toEqual([]);
});

test("web_stale_schema_keeps_input_and_reloads", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await fireEvent.click(view.getByRole("button", { name: "Rename table" }));
  const form = within(await view.findByRole("dialog"));
  await fireEvent.input(form.getByLabelText("Table name"), {
    target: { value: "Camping gear" },
  });

  const stored = fake.tables[0];
  if (!stored) throw new Error("table missing");
  fake.tables = [{ ...stored, revision: 5, title: "Inventory 2027" }];

  await fireEvent.click(form.getByRole("button", { name: "Save" }));
  await form.findByText(/changed this table/i);
  expect(form.getByLabelText<HTMLInputElement>("Table name").value).toBe(
    "Camping gear",
  );
  const firstPatch = fake.sent
    .filter(({ method }) => method === "PATCH")
    .at(-1);
  expect(firstPatch?.headers.get("If-Match")).toBe('"4"');

  await fireEvent.click(form.getByRole("button", { name: "Reload" }));
  const save = await form.findByRole("button", { name: "Save" });
  expect(form.getByLabelText<HTMLInputElement>("Table name").value).toBe(
    "Camping gear",
  );

  await fireEvent.click(save);
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  const patches = fake.sent.filter(
    ({ method, path }) =>
      method === "PATCH" && path === `/api/tables/v1/tables/${tableId}`,
  );
  expect(patches).toHaveLength(2);
  expect(patches[1]?.headers.get("If-Match")).toBe('"5"');
  expect(patches[1]?.headers.get("Idempotency-Key")).not.toBe(
    patches[0]?.headers.get("Idempotency-Key"),
  );
  expect(fake.tables[0]?.title).toBe("Camping gear");
});

test("web_resync_keeps_draft_and_explicit_refresh_resyncs", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const { ctx, view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await fireEvent.click(view.getByRole("button", { name: /^Open row Drill/ }));
  const form = within(await view.findByRole("dialog"));
  await fireEvent.input(form.getByLabelText("Price"), {
    target: { value: "88.00" },
  });

  const stored = fake.tables[0];
  if (!stored) throw new Error("table missing");
  fake.tables = [{ ...stored, revision: 5, title: "Inventory 2027" }];
  document.dispatchEvent(new Event("visibilitychange"));
  await waitFor(() => {
    expect(view.getByRole("heading", { name: "Inventory 2027" })).toBeTruthy();
  });
  expect(view.getByRole("dialog")).toBeTruthy();
  expect(form.getByLabelText<HTMLInputElement>("Price").value).toBe("88.00");

  const reads = fake.sent.filter(
    ({ method, path }) =>
      method === "GET" && path === `/api/tables/v1/tables/${tableId}`,
  ).length;
  await fireEvent.click(view.getByRole("button", { name: "Refresh" }));
  await waitFor(() => {
    expect(
      fake.sent.filter(
        ({ method, path }) =>
          method === "GET" && path === `/api/tables/v1/tables/${tableId}`,
      ).length,
    ).toBeGreaterThan(reads);
  });
  expect(view.getByRole("dialog")).toBeTruthy();
  expect(form.getByLabelText<HTMLInputElement>("Price").value).toBe("88.00");
  expect(ctx.calls.navigate).toEqual([]);
});

test("web_revocation_resync_clears_detail_dialog_and_cursors", async () => {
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
  const { ctx, container, view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await view.findByText("Saw");
  await fireEvent.click(view.getByRole("button", { name: /^Open row Drill/ }));
  const form = within(await view.findByRole("dialog"));
  await fireEvent.input(form.getByLabelText("Price"), {
    target: { value: "55.00" },
  });

  fake.denied = 403;
  document.dispatchEvent(new Event("visibilitychange"));
  await view.findByText("Access revoked");
  expect(view.queryByRole("dialog")).toBeNull();
  expect(view.queryByText("Drill")).toBeNull();
  expect(view.queryByText("Saw")).toBeNull();
  expect(container.textContent).not.toContain("55.00");
  expect(ctx.calls.navigate.at(-1)?.path).toBe("/");

  fake.denied = undefined;
  ctx.navigate(`/table/${tableId}`);
  await view.findByText("Drill");
  const rowReads = fake.sent.filter(
    ({ method, path }) =>
      method === "GET" && path === `/api/tables/v1/tables/${tableId}/rows`,
  );
  expect(rowReads.at(-1)?.search.get("cursor")).toBeNull();
});

test("web_explicit_refresh_denial_clears_open_dialog", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await fireEvent.click(view.getByRole("button", { name: /^Open row Drill/ }));
  const form = within(await view.findByRole("dialog"));
  await fireEvent.input(form.getByLabelText("Price"), {
    target: { value: "66.00" },
  });
  fake.denied = 404;
  await fireEvent.click(view.getByRole("button", { name: "Refresh" }));
  await view.findByText("Not found");
  expect(view.queryByRole("dialog")).toBeNull();
  expect(view.queryByText("Drill")).toBeNull();
});

test("web_navigation_clears_stale_problem", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  fake.fail = problem(
    500,
    "urn:stube:problem:internal",
    "Could not load the table",
  );
  const { ctx, view } = open(fake, `/table/${tableId}`);
  await view.findByText("Could not load the table");
  fake.fail = undefined;
  ctx.navigate("/");
  await view.findByRole("heading", { name: "Tables" });
  await view.findByText("Inventory");
});

test("web_create_retry_keeps_key_and_frozen_input", async () => {
  const fake = new Fake();
  const { view } = open(fake);
  await view.findByRole("heading", { name: "Tables" });
  await fireEvent.click(view.getByRole("button", { name: "New table" }));
  const form = within(await view.findByRole("dialog"));
  await fireEvent.input(form.getByLabelText("Table name"), {
    target: { value: "Home" },
  });
  fake.fail = problem(503, "urn:stube:problem:internal", "Unavailable");
  await fireEvent.click(form.getByRole("button", { name: "Create table" }));
  await form.findByText(/Could not confirm/);
  const first = fake.sent.find(({ method }) => method === "POST");
  expect(form.getByLabelText("Table name").matches(":disabled")).toBe(true);
  fake.fail = undefined;
  await fireEvent.input(form.getByLabelText("Table name"), {
    target: { value: "Camping" },
  });
  await fireEvent.click(form.getByRole("button", { name: "Try again" }));
  await view.findByRole("heading", { name: "Home" });
  const posts = fake.sent.filter(({ method }) => method === "POST");
  expect(posts).toHaveLength(2);
  expect(posts[1]?.headers.get("Idempotency-Key")).toBe(
    first?.headers.get("Idempotency-Key"),
  );
  expect(posts[1]?.body).toEqual({ title: "Home" });
  expect(fake.tables).toHaveLength(1);
  expect(fake.tables[0]?.title).toBe("Home");
});

test("web_create_after_refusal_uses_new_key_for_new_title", async () => {
  const fake = new Fake();
  const { view } = open(fake);
  await view.findByRole("heading", { name: "Tables" });
  await fireEvent.click(view.getByRole("button", { name: "New table" }));
  const form = within(await view.findByRole("dialog"));
  await fireEvent.input(form.getByLabelText("Table name"), {
    target: { value: "Home" },
  });
  fake.fail = problem(
    400,
    "urn:stube:problem:validation",
    "Validation failed",
    "Choose another name.",
  );
  await fireEvent.click(form.getByRole("button", { name: "Create table" }));
  await form.findByText("Choose another name.");
  const first = fake.sent.find(({ method }) => method === "POST");
  expect(form.getByLabelText("Table name").matches(":disabled")).toBe(false);
  fake.fail = undefined;
  await fireEvent.input(form.getByLabelText("Table name"), {
    target: { value: "Camping" },
  });
  await fireEvent.click(form.getByRole("button", { name: "Create table" }));
  await view.findByRole("heading", { name: "Camping" });
  const posts = fake.sent.filter(({ method }) => method === "POST");
  expect(posts).toHaveLength(2);
  expect(posts[1]?.headers.get("Idempotency-Key")).not.toBe(
    first?.headers.get("Idempotency-Key"),
  );
  expect(posts[1]?.body).toEqual({ title: "Camping" });
  expect(fake.tables[0]?.title).toBe("Camping");
});

test("web_editor_helper_describes_row_values", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await fireEvent.click(view.getByRole("button", { name: /^Open row Drill/ }));
  const dialog = await view.findByRole("dialog");
  expect(dialog.textContent).toContain("Edit the values, then save.");
  expect(dialog.textContent).not.toContain("Edit the columns, then save.");
});

test("web_refresh_reloads_rows_with_query_and_keeps_draft", async () => {
  await page.viewport(360, 740);
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  const rowReads = () =>
    fake.sent.filter(
      ({ method, path }) =>
        method === "GET" && path === `/api/tables/v1/tables/${tableId}/rows`,
    );

  await fireEvent.click(view.getByRole("combobox", { name: "Filter column" }));
  await fireEvent.click(view.getByRole("option", { name: "Name" }));
  await fireEvent.input(view.getByLabelText("Filter value"), {
    target: { value: "Drill" },
  });
  await waitFor(() => {
    expect(rowReads().at(-1)?.search.get("filter_field")).toBe(nameField);
  });
  await fireEvent.click(view.getByRole("combobox", { name: "Sort by" }));
  await fireEvent.click(view.getByRole("option", { name: "Price" }));
  await waitFor(() => {
    expect(rowReads().at(-1)?.search.get("sort_field")).toBe(priceField);
  });
  await fireEvent.click(view.getByRole("combobox", { name: "Sort direction" }));
  await fireEvent.click(view.getByRole("option", { name: "Descending" }));
  await waitFor(() => {
    expect(rowReads().at(-1)?.search.get("descending")).toBe("true");
  });
  await view.findByText("Drill");

  await fireEvent.click(view.getByRole("button", { name: /^Open row Drill/ }));
  const form = within(await view.findByRole("dialog"));
  await fireEvent.input(form.getByLabelText("Price"), {
    target: { value: "99.00" },
  });

  const stored = fake.rows.get(tableId)?.[0];
  if (!stored) throw new Error("row missing");
  fake.rows.set(tableId, [
    {
      ...stored,
      revision: stored.revision + 1,
      cells: {
        ...stored.cells,
        [priceField]: { kind: "decimal", value: "25.00" },
      },
    },
  ]);

  const before = rowReads().length;
  const refresh = within(view.getByRole("banner")).getByRole("button", {
    name: "Refresh",
  });
  await fireEvent.click(refresh);
  await waitFor(() => {
    expect(rowReads().length).toBeGreaterThan(before);
  });
  await waitFor(() => {
    expect(view.getAllByText("25.00").length).toBeGreaterThan(0);
  });
  const last = rowReads().at(-1);
  expect(last?.search.get("filter_field")).toBe(nameField);
  expect(last?.search.get("filter_kind")).toBe("text");
  expect(last?.search.get("filter_value")).toBe("Drill");
  expect(last?.search.get("sort_field")).toBe(priceField);
  expect(last?.search.get("descending")).toBe("true");
  expect(last?.search.get("cursor")).toBeNull();
  expect(view.getByRole("dialog")).toBeTruthy();
  expect(form.getByLabelText<HTMLInputElement>("Price").value).toBe("99.00");
});

test("web_refresh_closes_owner_schema_after_role_downgrade", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await fireEvent.click(view.getByRole("button", { name: "Rename table" }));
  await view.findByRole("dialog");
  fake.tables = [{ ...inventory, revision: 5, role: "editor" }];
  await fireEvent.click(view.getByRole("button", { name: "Refresh" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(view.queryByRole("button", { name: "Rename table" })).toBeNull();
  expect(view.queryByRole("button", { name: "Add column" })).toBeNull();
  await view.findByText("Drill");
});

test("web_refresh_downgrade_disables_open_new_row", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await fireEvent.click(view.getByRole("button", { name: "New row" }));
  let form = within(await view.findByRole("dialog"));
  await fireEvent.input(form.getByLabelText("Name"), {
    target: { value: "Ladder" },
  });
  fake.tables = [{ ...inventory, revision: 5, role: "reader" }];
  await fireEvent.click(view.getByRole("button", { name: "Refresh" }));
  await waitFor(() => {
    expect(view.queryByRole("button", { name: "New row" })).toBeNull();
  });
  form = within(await view.findByRole("dialog"));
  expect(form.getByLabelText("Name").matches(":disabled")).toBe(true);
  expect(form.queryByRole("button", { name: "Add row" })).toBeNull();
  expect(form.getByRole("button", { name: "Close" })).toBeTruthy();
});
