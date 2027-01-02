import {
  cleanup,
  fireEvent,
  render,
  waitFor,
  within,
} from "@testing-library/svelte";
import { page } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import Root from "../src/Root.svelte";
import {
  Fake,
  dateField,
  drill,
  insuredField,
  inventory,
  nameField,
  priceField,
  tableId,
  type Row,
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

type View = ReturnType<typeof open>["view"];

const rowsPath = `/api/tables/v1/tables/${tableId}/rows`;

function rowRequests(fake: Fake) {
  return fake.sent.filter(
    ({ method, path }) => method === "GET" && path === rowsPath,
  );
}

async function choose(view: View, label: string, option: string) {
  await fireEvent.click(view.getByRole("combobox", { name: label }));
  await fireEvent.click(view.getByRole("option", { name: option }));
}

/** In a narrow window the controls wait behind a button. */
const openControls = (view: View) =>
  fireEvent.click(view.getByRole("button", { name: "Filter and sort" }));

function filterValue(view: View) {
  return view.getByLabelText<HTMLInputElement>("Filter value");
}

test("web_search_landmark_contains_filter_and_sort_controls", async () => {
  await page.viewport(360, 740);
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await openControls(view);
  const search = view.getByRole("search", { name: "Filter and sort" });
  const controls = within(search);
  expect(
    controls.getByRole("combobox", { name: "Filter column" }),
  ).toBeTruthy();
  expect(controls.getByLabelText("Filter value")).toBeTruthy();
  expect(controls.getByRole("combobox", { name: "Sort by" })).toBeTruthy();
  expect(
    controls.getByRole("combobox", { name: "Sort direction" }),
  ).toBeTruthy();
});

test("web_filter_sort_share_export_and_revoke", async () => {
  await page.viewport(1100, 800);
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const { container, view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  expect(view.getByRole("table", { name: "Inventory" })).toBeTruthy();

  await fireEvent.click(view.getByRole("button", { name: "Name" }));
  await waitFor(() => {
    expect(rowRequests(fake).at(-1)?.search.get("sort_field")).toBe(nameField);
  });
  await waitFor(() => {
    expect(rowRequests(fake).at(-1)?.search.get("descending")).toBe("false");
  });
  await fireEvent.click(view.getByRole("button", { name: "Name" }));
  await waitFor(() => {
    expect(rowRequests(fake).at(-1)?.search.get("descending")).toBe("true");
  });

  const expectQuery = async (expected: Record<string, string | null>) => {
    await waitFor(() => {
      const search = rowRequests(fake).at(-1)?.search;
      expect(search).toBeTruthy();
      for (const [name, value] of Object.entries(expected))
        expect(search?.get(name)).toBe(value);
    });
  };

  await choose(view, "Filter column", "Name");
  await fireEvent.input(filterValue(view), { target: { value: "Drill" } });
  await expectQuery({
    sort_field: nameField,
    descending: "true",
    filter_field: nameField,
    filter_kind: "text",
    filter_value: "Drill",
    cursor: null,
  });

  await choose(view, "Filter column", "Price");
  expect(filterValue(view).value).toBe("");
  await fireEvent.input(filterValue(view), { target: { value: "12.30" } });
  await expectQuery({
    filter_field: priceField,
    filter_kind: "decimal",
    filter_value: "12.30",
    cursor: null,
  });

  await choose(view, "Filter column", "Bought");
  await fireEvent.input(filterValue(view), {
    target: { value: "2027-01-05" },
  });
  await expectQuery({
    filter_field: dateField,
    filter_kind: "date",
    filter_value: "2027-01-05",
  });

  await choose(view, "Filter column", "Insured");
  await fireEvent.input(filterValue(view), { target: { value: "true" } });
  await expectQuery({
    filter_field: insuredField,
    filter_kind: "boolean",
    filter_value: "true",
  });

  await fireEvent.input(filterValue(view), { target: { value: "maybe" } });
  await view.findByText("Enter true or false.");
  await new Promise((resolve) => setTimeout(resolve, 300));
  expect(rowRequests(fake).at(-1)?.search.get("filter_value")).toBe("true");

  await fireEvent.click(view.getByRole("button", { name: "Clear filter" }));
  await expectQuery({
    filter_field: null,
    filter_kind: null,
    filter_value: null,
    sort_field: nameField,
    descending: "true",
    cursor: null,
  });
  expect(filterValue(view).value).toBe("");
  expect(view.queryByText("Enter true or false.")).toBeNull();

  await choose(view, "Filter column", "Name");
  await fireEvent.input(filterValue(view), { target: { value: "Drill" } });
  await expectQuery({
    filter_field: nameField,
    filter_kind: "text",
    filter_value: "Drill",
  });
  await view.findByText("Drill");
  const beforeEdit = rowRequests(fake).length;
  await fireEvent.click(view.getByRole("button", { name: /^Open row Drill/ }));
  const form = within(await view.findByRole("dialog"));
  await fireEvent.input(form.getByLabelText("Price"), {
    target: { value: "15.50" },
  });
  await fireEvent.click(form.getByRole("button", { name: "Save" }));
  await waitFor(() => {
    const requests = rowRequests(fake);
    expect(requests.length).toBeGreaterThan(beforeEdit);
    const search = requests.at(-1)?.search;
    expect(search?.get("filter_field")).toBe(nameField);
    expect(search?.get("filter_value")).toBe("Drill");
    expect(search?.get("cursor")).toBeNull();
  });
  await waitFor(() => {
    expect(view.getAllByText("15.50").length).toBeGreaterThan(0);
  });
  expect(await axeViolations(container)).toEqual([]);
});

test("web_invalid_boolean_filter_reports_without_clearing_query", async () => {
  await page.viewport(1100, 800);
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await choose(view, "Filter column", "Insured");
  await fireEvent.input(filterValue(view), { target: { value: "true" } });
  await waitFor(() => {
    expect(rowRequests(fake).at(-1)?.search.get("filter_value")).toBe("true");
  });
  const before = rowRequests(fake).length;
  await fireEvent.input(filterValue(view), { target: { value: "maybe" } });
  await view.findByText("Enter true or false.");
  expect(filterValue(view).getAttribute("aria-invalid")).toBe("true");
  await new Promise((resolve) => setTimeout(resolve, 300));
  expect(rowRequests(fake)).toHaveLength(before);
  expect(rowRequests(fake).at(-1)?.search.get("filter_value")).toBe("true");
});

test("web_compact_filter_and_sort_reach_every_field", async () => {
  await page.viewport(360, 740);
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await openControls(view);

  await choose(view, "Filter column", "Insured");
  await fireEvent.input(filterValue(view), { target: { value: "false" } });
  await waitFor(() => {
    const search = rowRequests(fake).at(-1)?.search;
    expect(search?.get("filter_field")).toBe(insuredField);
    expect(search?.get("filter_kind")).toBe("boolean");
    expect(search?.get("filter_value")).toBe("false");
  });

  await choose(view, "Sort by", "Price");
  await waitFor(() => {
    const search = rowRequests(fake).at(-1)?.search;
    expect(search?.get("sort_field")).toBe(priceField);
    expect(search?.get("descending")).toBe("false");
    expect(search?.get("filter_field")).toBe(insuredField);
  });

  await choose(view, "Sort direction", "Descending");
  await waitFor(() => {
    const search = rowRequests(fake).at(-1)?.search;
    expect(search?.get("sort_field")).toBe(priceField);
    expect(search?.get("descending")).toBe("true");
    expect(search?.get("filter_value")).toBe("false");
  });
});

test("web_grid_fits_wide_without_horizontal_scroll", async () => {
  await page.viewport(1024, 800);
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const { container, view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await waitFor(() => {
    const spills = [...container.querySelectorAll<HTMLElement>("*")]
      .filter((element) => {
        const overflow = getComputedStyle(element).overflowX;
        return (
          (overflow === "auto" || overflow === "scroll") &&
          element.scrollWidth > element.clientWidth + 1
        );
      })
      .map(
        (element) =>
          `${element.tagName.toLowerCase()} ${String(element.scrollWidth)}>${String(element.clientWidth)}`,
      );
    expect(spills).toEqual([]);
  });
});

test("web_query_race_and_loading_more", async () => {
  await page.viewport(1100, 800);
  const fake = new Fake();
  fake.tables = [inventory];
  const saw: Row = {
    ...drill,
    id: "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b21",
    cells: { [nameField]: { kind: "text", value: "Saw" } },
  };
  fake.rows.set(tableId, [drill, saw]);
  fake.pageLimit = 1;
  const respond = fake.fetch.bind(fake);
  let held = false;
  let release: (() => void) | undefined;
  const stale = new Promise<void>((resolve) => {
    release = resolve;
  });
  fake.fetch = async (input, init) => {
    const url = new URL(input, "https://stube.example");
    const method = (init?.method ?? "GET").toUpperCase();
    if (url.pathname === rowsPath && method === "GET") {
      const filtered = url.searchParams.has("filter_field");
      const sorted = url.searchParams.has("sort_field");
      if (!filtered && !sorted && url.searchParams.get("cursor") === "1") {
        held = true;
        await stale;
        return respond(input, init);
      }
      if (filtered || sorted) {
        const response = await respond(input, init);
        const data = (await response.json()) as {
          items: unknown[];
          next_cursor: string | null;
        };
        return Fake.json({ items: data.items, next_cursor: null });
      }
    }
    return respond(input, init);
  };

  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await waitFor(() => {
    expect(held).toBe(true);
  });

  await fireEvent.click(view.getByRole("button", { name: "Name" }));
  await waitFor(() => {
    const search = rowRequests(fake).at(-1)?.search;
    expect(search?.get("sort_field")).toBe(nameField);
    expect(search?.get("cursor")).toBeNull();
  });
  await waitFor(() => {
    expect(view.queryByText("Loading more…")).toBeNull();
  });

  release?.();
  await waitFor(() => {
    expect(
      rowRequests(fake).some(
        ({ search }) =>
          search.get("cursor") === "1" &&
          search.get("sort_field") === null &&
          search.get("filter_field") === null,
      ),
    ).toBe(true);
  });
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(view.queryByText("Saw")).toBeNull();
  expect(view.queryByText("Loading more…")).toBeNull();
});

test("web_columns_collapse_and_empty_add_column", async () => {
  await page.viewport(1100, 800);
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  const toggle = view.getByRole("button", { name: "Columns" });
  expect(toggle.getAttribute("aria-expanded")).toBe("false");
  expect(view.queryByRole("button", { name: "Rename Name" })).toBeNull();
  expect(view.queryByRole("button", { name: "Add column" })).toBeNull();
  await fireEvent.click(toggle);
  expect(toggle.getAttribute("aria-expanded")).toBe("true");
  await view.findByRole("button", { name: "Rename Name" });
  await view.findByRole("button", { name: "Add column" });

  cleanup();
  const empty = new Fake();
  empty.tables = [{ ...inventory, fields: [] }];
  empty.rows.set(tableId, []);
  const second = open(empty, `/table/${tableId}`);
  await second.view.findByRole("button", { name: "Add column" });
  expect(second.view.queryByRole("button", { name: "Columns" })).toBeNull();
});
