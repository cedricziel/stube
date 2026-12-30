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
import {
  Fake,
  drill,
  inventory,
  priceField,
  tableId,
  type HouseholdApp,
} from "./fake.ts";

afterEach(async () => {
  cleanup();
  await page.viewport(360, 740);
});

type Fetch = (path: string, init?: RequestInit) => Promise<Response>;

function open(fake: Fake, route = "/", wrap?: (fetch: Fetch) => Fetch) {
  const ctx = fake.context(route);
  if (wrap) {
    const original: Fetch = ctx.api.fetch.bind(ctx.api);
    ctx.api.fetch = wrap(original);
  }
  const result = render(Root, { ctx });
  return { ctx, container: result.container, view: within(result.container) };
}

type View = ReturnType<typeof open>["view"];

const appRoute = (id: string) => `/app/${id}`;
const localApp = (id: string) => id.slice(-36);

function expectNoOwnerControls(view: View) {
  expect(
    view.queryByRole("button", {
      name: /publish as app|remove.*app|unpublish/i,
    }),
  ).toBeNull();
  expect(view.queryByRole("button", { name: "Rename table" })).toBeNull();
  expect(view.queryByRole("button", { name: "Share" })).toBeNull();
  expect(view.queryByRole("button", { name: "Columns" })).toBeNull();
}

test("web_app_link_validates_table_id_before_fetching_grid", async () => {
  const fake = new Fake();
  const app: HouseholdApp = {
    id: "stube:tables:app:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b51",
    table_id: tableId,
    name: "Inventory",
    icon: "grid",
  };
  fake.tables = [inventory];
  fake.apps = [app];
  const detailPath = `/api/tables/v1/apps/${localApp(app.id)}`;
  const { view } = open(
    fake,
    appRoute(app.id),
    (fetch) => async (path, init) => {
      if (path === detailPath)
        return Response.json({ ...app, table_id: "../outside" });
      return fetch(path, init);
    },
  );
  await view.findByText("Not found");
  expect(
    fake.sent.filter(
      ({ method, path }) =>
        method === "GET" && /^\/api\/tables\/v1\/tables\/[^/]+$/.test(path),
    ),
  ).toEqual([]);
});

test("web_reader_cannot_manage_or_edit", async () => {
  await page.viewport(1100, 800);
  const fake = new Fake();
  const app: HouseholdApp = {
    id: "stube:tables:app:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b21",
    table_id: tableId,
    name: "Home Inventory",
    icon: "folder",
  };
  fake.tables = [{ ...inventory, role: "editor" }];
  fake.rows.set(tableId, [drill]);
  fake.apps = [app];
  const first = open(fake, appRoute(app.id));
  const { ctx } = first;
  let { container, view } = first;
  await view.findByText("Drill");
  expect(view.getByRole("table", { name: "Inventory" })).toBeTruthy();
  expectNoOwnerControls(view);
  expect(view.getByRole("button", { name: "New row" })).toBeTruthy();
  expect(
    fake.sent.some(
      ({ method, path }) =>
        method === "GET" && path === `/api/tables/v1/apps/${localApp(app.id)}`,
    ),
  ).toBe(true);

  const opener = view.getByRole("button", { name: /^Open row Drill/ });
  opener.focus();
  await userEvent.keyboard("{Enter}");
  const form = within(await view.findByRole("dialog"));
  await waitFor(() => {
    expect(document.activeElement).toBe(form.getByLabelText("Name"));
  });
  await fireEvent.input(form.getByLabelText("Price"), {
    target: { value: "14.00" },
  });
  await fireEvent.click(form.getByRole("button", { name: "Save" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  await waitFor(() => {
    expect(view.getAllByText("14.00").length).toBeGreaterThan(0);
  });
  expect(fake.rows.get(tableId)?.[0]?.cells[priceField]).toEqual({
    kind: "decimal",
    value: "14.00",
  });
  expect(
    fake.sent.some(
      ({ method, path }) =>
        method === "PATCH" &&
        path === `/api/tables/v1/tables/${tableId}/rows/${drill.id}`,
    ),
  ).toBe(true);

  const appReads = () =>
    fake.sent.filter(
      ({ method, path }) =>
        method === "GET" && path === `/api/tables/v1/apps/${localApp(app.id)}`,
    ).length;
  const appReadBefore = appReads();
  await fireEvent.click(view.getByRole("button", { name: /^Open row Drill/ }));
  const draft = within(await view.findByRole("dialog"));
  await fireEvent.input(draft.getByLabelText("Price"), {
    target: { value: "55.00" },
  });
  fake.denied = 404;
  document.dispatchEvent(new Event("visibilitychange"));
  await view.findByText("Not found");
  await waitFor(() => {
    expect(appReads()).toBeGreaterThan(appReadBefore);
  });
  expect(view.queryByRole("dialog")).toBeNull();
  expect(view.queryByText("Drill")).toBeNull();
  expect(container.textContent).not.toContain("55.00");
  expect(ctx.calls.navigate.at(-1)?.path).toBe("/");

  fake.denied = undefined;
  cleanup();
  await page.viewport(360, 740);
  fake.tables = [{ ...inventory, role: "reader" }];
  fake.rows.set(tableId, [drill]);
  ({ container, view } = open(fake, appRoute(app.id)));
  await view.findByText("Drill");
  expect(view.getByRole("table", { name: "Inventory" })).toBeTruthy();
  expectNoOwnerControls(view);
  expect(view.queryByRole("button", { name: "New row" })).toBeNull();
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(360);
  expect(await axeViolations(container)).toEqual([]);
  await fireEvent.click(view.getByRole("button", { name: /^Open row Drill/ }));
  const read = within(await view.findByRole("dialog"));
  const name = read.getByLabelText<HTMLInputElement>("Name");
  expect(name.matches(":disabled")).toBe(true);
  expect(read.queryByRole("button", { name: "Save" })).toBeNull();
  expect(read.queryByRole("button", { name: "Delete row" })).toBeNull();
  expect(read.getByRole("button", { name: "Close" })).toBeTruthy();

  cleanup();
  ({ view } = open(fake, `/table/${tableId}`));
  await view.findByText("Drill");
  expectNoOwnerControls(view);
  expect(view.queryByRole("button", { name: "New row" })).toBeNull();
});
