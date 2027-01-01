import { fireEvent, waitFor } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { sayingDu } from "../../../../../web/packages/ui/test/german.ts";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import {
  bread,
  definition,
  garage,
  milk,
  nameField,
  oil,
  oneDecimal,
  pantry,
  privateList,
  problem,
  readOnlyList,
  shopping,
  tableId,
} from "./fake.ts";
import {
  chooseField,
  closeAll,
  fillRule,
  household,
  open,
  pickRow,
  pickTable,
} from "./household.ts";

afterEach(closeAll);

test("web_launcher_to_confirmed_pantry_rule", async () => {
  const fake = household();
  fake.rules = [];
  const { ctx, view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  expect(
    await view.findByText(
      "Set up a rule to add a shopping item when stock runs low.",
    ),
  ).toBeTruthy();
  await fireEvent.click(view.getByRole("button", { name: "New rule" }));
  await view.findByRole("heading", { name: "Set up a rule" });
  await fillRule(view);
  expect(view.getByLabelText<HTMLInputElement>("Item").value).toBe("Milk");
  expect(
    view.getByText("When Stock of Milk falls below Minimum (now 5, minimum 2)"),
  ).toBeTruthy();
  expect(view.getByText("Milk is added to Shopping.")).toBeTruthy();
  expect(
    view.getByText(
      "Nothing is added now. It happens each time the stock falls from the minimum or more to below it.",
    ),
  ).toBeTruthy();
  await fireEvent.click(view.getByRole("button", { name: "Turn on rule" }));
  await view.findByRole("heading", { name: "Workflows" });
  const item = await view.findByRole("listitem");
  expect(item.textContent).toContain("Milk");
  expect(item.textContent).toContain("Pantry → Shopping");
  expect(item.textContent).toContain("On");
  expect(await view.findByText("Rule turned on.")).toBeTruthy();
  expect(ctx.calls.navigate.at(-1)).toEqual({ path: "/", replace: true });

  const create = fake.sent.find(
    ({ method, path }) =>
      method === "POST" && path === "/api/workflows/v1/rules",
  );
  expect(create?.body).toEqual(definition());
  const made = fake.rules[0];
  if (!made) throw new Error("rule missing");
  const enable = fake.sent.find(
    ({ method, path }) =>
      method === "POST" &&
      path === `/api/workflows/v1/rules/${made.id.slice(-36)}/enable`,
  );
  expect(enable?.body).toEqual(create?.body);
  expect(enable?.headers.get("If-Match")).toBe('"1"');
  expect(enable?.headers.get("Idempotency-Key")).toBeTruthy();
  expect(enable?.headers.get("Idempotency-Key")).not.toBe(
    create?.headers.get("Idempotency-Key"),
  );
});

test("web_private_lists_one_number_table_and_no_shared_list", async () => {
  const fake = household();
  fake.tables = [pantry, oneDecimal];
  fake.lists = [privateList, readOnlyList, shopping];
  const { view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  const unusable = await view.findByRole<HTMLInputElement>("radio", {
    name: "One number",
  });
  expect(unusable.disabled).toBe(true);
  expect(view.getByText("Needs two number fields.")).toBeTruthy();
  expect(view.getByRole("radio", { name: "Shopping" })).toBeTruthy();
  expect(view.queryByRole("radio", { name: "My private" })).toBeNull();
  expect(view.queryByRole("radio", { name: "Read only" })).toBeNull();
  expect(
    view.getByText(
      "Everyone in this household except guests can see this list.",
    ),
  ).toBeTruthy();
  fake.lists = [privateList, readOnlyList];
  fake.resync();
  expect(
    await view.findByText(/A shared list is needed in Tasks/),
  ).toBeTruthy();
  expect(view.queryByRole("radio", { name: "Shopping" })).toBeNull();
});

test("web_row_search_goes_to_server_and_rows_page", async () => {
  const fake = household();
  fake.rowPageLimit = 1;
  fake.rows.set(tableId, [milk, bread]);
  const { view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await pickTable(view);
  await view.findByRole("combobox", { name: "Row" });
  await fireEvent.click(view.getByRole("combobox", { name: "Row" }));
  expect(await view.findByRole("option", { name: "Milk" })).toBeTruthy();
  expect(view.queryByRole("option", { name: "Bread" })).toBeNull();
  await fireEvent.keyDown(view.getByRole("combobox", { name: "Row" }), {
    key: "Escape",
  });
  await fireEvent.click(
    await view.findByRole("button", { name: "Load more rows" }),
  );
  await fireEvent.click(await view.findByRole("combobox", { name: "Row" }));
  expect(await view.findByRole("option", { name: "Bread" })).toBeTruthy();
  await fireEvent.keyDown(view.getByRole("combobox", { name: "Row" }), {
    key: "Escape",
  });
  const nextRows = fake.sent.find(
    ({ method, path, search }) =>
      method === "GET" &&
      path === `/api/tables/v1/tables/${tableId}/rows` &&
      search.get("cursor") === "1",
  );
  expect(nextRows).toBeTruthy();

  const before = fake.sent.length;
  await fireEvent.input(view.getByLabelText("Search rows"), {
    target: { value: "mil" },
  });
  await waitFor(() => {
    const searched = fake.sent
      .slice(before)
      .find(
        ({ method, path }) =>
          method === "GET" && path === `/api/tables/v1/tables/${tableId}/rows`,
      );
    expect(searched?.search.get("filter_field")).toBe(nameField);
    expect(searched?.search.get("filter_kind")).toBe("text");
    expect(searched?.search.get("filter_value")).toBe("mil");
  });
  await fireEvent.click(await view.findByRole("combobox", { name: "Row" }));
  expect(await view.findByRole("option", { name: "Milk" })).toBeTruthy();
  expect(view.queryByRole("option", { name: "Bread" })).toBeNull();
});

test("web_choice_change_clears_later_choices", async () => {
  const fake = household();
  fake.tables = [pantry, garage];
  fake.rows.set(tableId, [milk]);
  fake.rows.set(garage.id, [oil]);
  const { view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await fillRule(view);
  await fireEvent.click(await view.findByRole("radio", { name: "Garage" }));
  await view.findByRole("heading", { name: "Row" });
  expect(view.getByLabelText<HTMLInputElement>("Item").value).toBe("");
  expect(
    view.getByRole("combobox", { name: "Stock field" }).textContent,
  ).toContain("Choose");
  expect(
    view.getByRole<HTMLInputElement>("radio", { name: "Shopping" }).checked,
  ).toBe(true);
  expect(view.getByText(/Choose a table, row, two fields/)).toBeTruthy();
  await pickRow(view, "Oil");
  await chooseField(view, "Stock field", "Spare");
  await chooseField(view, "Minimum field", "Limit");
  expect(view.getByText(/When Spare of Oil/)).toBeTruthy();
  await chooseField(view, "Stock field", "Limit");
  expect(
    view.getByRole("combobox", { name: "Minimum field" }).textContent,
  ).toContain("Choose");
  expect(view.getByText(/Choose a table, row, two fields/)).toBeTruthy();
});

test("web_item_validation_and_review_notes", async () => {
  const fake = household();
  fake.rows.set(tableId, [bread]);
  const { view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await fillRule(view, { row: "Bread" });
  expect(
    view.getByText(
      "When Stock of Bread falls below Minimum (now 1, minimum 2)",
    ),
  ).toBeTruthy();
  expect(
    view.getByText(
      "The stock is already below the minimum. Raise it to the minimum or more first.",
    ),
  ).toBeTruthy();
  const item = view.getByLabelText<HTMLInputElement>("Item");
  await fireEvent.input(item, { target: { value: "   " } });
  await fireEvent.click(view.getByRole("button", { name: "Turn on rule" }));
  expect(view.getByText("Enter 1 to 200 characters.")).toBeTruthy();
  expect(
    fake.sent.some(
      ({ method, path }) =>
        method === "POST" && path === "/api/workflows/v1/rules",
    ),
  ).toBe(false);
});

test("web_search_rows_sits_under_row_heading", async () => {
  const fake = household();
  const { view } = await open(fake, "/new");
  await pickTable(view);
  const heading = await view.findByRole("heading", { name: "Row" });
  const search = view.getByLabelText("Search rows");
  const rows = await view.findByRole("combobox", { name: "Row" });
  expect(
    heading.compareDocumentPosition(search) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
  expect(
    search.compareDocumentPosition(rows) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
});

test("web_editor_keyboard_and_axe", async () => {
  const fake = household();
  const { container, view } = await open(fake, "/");
  const heading = await view.findByRole("heading", { name: "Workflows" });
  await waitFor(() => {
    expect(document.activeElement).toBe(heading);
  });
  expect(await axeViolations(container)).toEqual([]);
  const newRule = await view.findByRole("button", { name: "New rule" });
  newRule.focus();
  await userEvent.keyboard("{Enter}");
  const editorHeading = await view.findByRole("heading", {
    name: "Set up a rule",
  });
  expect(document.activeElement).toBe(editorHeading);
  expect(await axeViolations(container)).toEqual([]);

  const table = await view.findByRole("radio", { name: "Pantry" });
  table.focus();
  await userEvent.keyboard(" ");
  const row = await view.findByRole("combobox", { name: "Row" });
  row.focus();
  await userEvent.keyboard("{Enter}");
  await userEvent.keyboard("{Enter}");
  const stock = await view.findByRole("combobox", { name: "Stock field" });
  stock.focus();
  await userEvent.keyboard("{Enter}");
  await userEvent.keyboard("{Enter}");
  const minimum = await view.findByRole("combobox", {
    name: "Minimum field",
  });
  minimum.focus();
  await userEvent.keyboard("{Enter}");
  await userEvent.keyboard("{Enter}");
  const list = await view.findByRole("radio", { name: "Shopping" });
  list.focus();
  await userEvent.keyboard(" ");
  expect(view.getByLabelText<HTMLInputElement>("Item").value).toBe("Milk");
  expect(view.getByText("Milk is added to Shopping.")).toBeTruthy();
  const confirm = view.getByRole("button", { name: "Turn on rule" });
  confirm.focus();
  await userEvent.keyboard("{Enter}");
  await view.findByRole("heading", { name: "Workflows" });
  await waitFor(() => {
    expect(document.activeElement).toBe(
      view.getByRole("button", { name: "New rule" }),
    );
  });
  const again = view.getByRole("button", { name: "New rule" });
  again.focus();
  await userEvent.keyboard("{Enter}");
  await view.findByRole("heading", { name: "Set up a rule" });
  const cancel = await view.findByRole("button", { name: "Cancel" });
  cancel.focus();
  await userEvent.keyboard("{Enter}");
  await view.findByRole("heading", { name: "Workflows" });
  await waitFor(() => {
    expect(document.activeElement).toBe(
      view.getByRole("button", { name: "New rule" }),
    );
  });
});

test("web_editor_german_and_formal", async () => {
  const fake = household();
  fake.tables = [oneDecimal];
  const { view } = await open(fake, "/new", "de");
  expect(
    await view.findByRole("heading", { name: "Regel einrichten" }),
  ).toBeTruthy();
  expect(await view.findByText("Braucht zwei Zahlenfelder.")).toBeTruthy();
  expect(sayingDu(de)).not.toBeNull();
  await closeAll();

  const formal = household();
  formal.tables = [];
  const { view: formalView } = await open(formal, "/new", "de-x-formal");
  expect(
    await formalView.findByRole("heading", { name: "Regel einrichten" }),
  ).toBeTruthy();
  expect(
    await formalView.findByText(deFormal.editor.reviewPending),
  ).toBeTruthy();
  expect(sayingDu(deFormal)).toBeNull();
});

test("web_rows_append_clears_when_refresh_overtakes", async () => {
  const fake = household();
  fake.rowPageLimit = 1;
  fake.rows.set(tableId, [milk, bread]);
  const { view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await pickTable(view);
  const more = await view.findByRole<HTMLButtonElement>("button", {
    name: "Load more rows",
  });
  let held = false;
  let release!: () => void;
  fake.after = ({ method, path, search }) => {
    if (
      !held &&
      method === "GET" &&
      path === `/api/tables/v1/tables/${tableId}/rows` &&
      search.get("cursor") === "1"
    ) {
      held = true;
      return new Promise<Response>((resolve) => {
        release = () => {
          resolve(
            new Response(
              JSON.stringify({ items: [bread], next_cursor: null }),
              {
                status: 200,
                headers: { "Content-Type": "application/json" },
              },
            ),
          );
        };
      });
    }
    return undefined;
  };
  await fireEvent.click(more);
  await waitFor(() => {
    expect(held).toBe(true);
  });
  const reads = () =>
    fake.sent.filter(
      ({ method, path, search }) =>
        method === "GET" &&
        path === `/api/tables/v1/tables/${tableId}/rows` &&
        search.get("cursor") === null,
    ).length;
  const before = reads();
  fake.resync();
  await waitFor(() => {
    expect(reads()).toBeGreaterThan(before);
  });
  await waitFor(() => {
    const button = view.getByRole<HTMLButtonElement>("button", {
      name: "Load more rows",
    });
    expect(button.hasAttribute("aria-busy")).toBe(false);
    expect(button.disabled).toBe(false);
  });
  release();
});

test("web_rows_search_overtakes_append_and_clears_loading", async () => {
  const fake = household();
  fake.rowPageLimit = 1;
  const powder: typeof bread = {
    ...bread,
    id: "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b29",
    cells: {
      ...bread.cells,
      [nameField]: { kind: "text", value: "Milk powder" },
    },
  };
  fake.rows.set(tableId, [milk, bread, powder]);
  const { view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await pickTable(view);
  const more = await view.findByRole<HTMLButtonElement>("button", {
    name: "Load more rows",
  });
  let held = false;
  let release!: () => void;
  fake.after = ({ method, path, search }) => {
    if (
      !held &&
      method === "GET" &&
      path === `/api/tables/v1/tables/${tableId}/rows` &&
      search.get("cursor") === "1"
    ) {
      held = true;
      return new Promise<Response>((resolve) => {
        release = () => {
          resolve(
            new Response(
              JSON.stringify({ items: [bread], next_cursor: null }),
              {
                status: 200,
                headers: { "Content-Type": "application/json" },
              },
            ),
          );
        };
      });
    }
    return undefined;
  };
  await fireEvent.click(more);
  await waitFor(() => {
    expect(held).toBe(true);
  });
  expect(
    view
      .getByRole<HTMLButtonElement>("button", { name: "Load more rows" })
      .getAttribute("aria-busy"),
  ).toBe("true");
  await fireEvent.input(view.getByLabelText("Search rows"), {
    target: { value: "mil" },
  });
  await new Promise((resolve) => setTimeout(resolve, 20));
  const overtaken = view.getByRole<HTMLButtonElement>("button", {
    name: "Load more rows",
  });
  expect(overtaken.hasAttribute("aria-busy")).toBe(false);
  expect(overtaken.disabled).toBe(false);
  release();
  await waitFor(() => {
    expect(
      fake.sent.some(
        ({ method, path, search }) =>
          method === "GET" &&
          path === `/api/tables/v1/tables/${tableId}/rows` &&
          search.get("filter_value") === "mil",
      ),
    ).toBe(true);
  });
  await waitFor(() => {
    expect(view.getByRole("combobox", { name: "Row" })).toBeTruthy();
  });
});

test("web_search_typed_before_confirm_runs_after_unlock", async () => {
  const fake = household();
  fake.rows.set(tableId, [milk, bread]);
  const { view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await fillRule(view);
  let held = false;
  let releaseRows!: () => void;
  let releaseCreate!: () => void;
  fake.after = ({ method, path }) => {
    if (
      !held &&
      method === "GET" &&
      path === `/api/tables/v1/tables/${tableId}/rows`
    ) {
      held = true;
      return new Promise<Response>((resolve) => {
        releaseRows = () => {
          resolve(
            new Response(JSON.stringify({ items: [milk], next_cursor: null }), {
              status: 200,
              headers: { "Content-Type": "application/json" },
            }),
          );
        };
      });
    }
    return undefined;
  };
  fake.before = ({ method, path }) => {
    if (method === "POST" && path === "/api/workflows/v1/rules") {
      return new Promise<Response>((resolve) => {
        releaseCreate = () => {
          resolve(
            problem(400, "urn:stube:problem:validation", "Validation failed"),
          );
        };
      });
    }
    return undefined;
  };
  fake.resync();
  await waitFor(() => {
    expect(held).toBe(true);
  });
  await fireEvent.input(view.getByLabelText("Search rows"), {
    target: { value: "mil" },
  });
  await fireEvent.click(view.getByRole("button", { name: "Turn on rule" }));
  await new Promise((resolve) => setTimeout(resolve, 300));
  releaseRows();
  releaseCreate();
  await view.findByRole("alert");
  await waitFor(() => {
    expect(
      fake.sent.some(
        ({ method, path, search }) =>
          method === "GET" &&
          path === `/api/tables/v1/tables/${tableId}/rows` &&
          search.get("filter_value") === "mil",
      ),
    ).toBe(true);
  });
  await waitFor(() => {
    expect(view.queryByRole("progressbar")).toBeNull();
  });
});
