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
  graceAccount,
  inventory,
  priceField,
  problem,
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

test("web_publish_launch_and_remove_inventory", async () => {
  await page.viewport(360, 740);
  const fake = new Fake();
  const gardenId = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b90";
  const gardenApp: HouseholdApp = {
    id: "stube:tables:app:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6a00",
    table_id: gardenId,
    name: "Garden Plan",
    icon: "folder",
  };
  fake.tables = [
    inventory,
    { ...inventory, id: gardenId, title: "Garden", role: "owner" },
  ];
  fake.rows.set(tableId, [drill]);
  fake.rows.set(gardenId, []);
  fake.grants.set(tableId, [{ account_id: graceAccount, role: "editor" }]);
  fake.apps = [gardenApp];
  let { container, view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");

  const publish = await view.findByRole("button", { name: "Publish as app" });
  expect(publish.textContent.trim()).toBe("Publish as app");
  publish.focus();
  await userEvent.keyboard("{Enter}");
  let dialog = within(await view.findByRole("dialog"));
  const dialogElement = view.getByRole("dialog");
  await waitFor(() => {
    expect(document.activeElement).toBe(dialog.getByLabelText("App name"));
  });
  const explanation = dialogElement.textContent;
  expect(explanation).toMatch(/(?:can )?already (?:see|read|view) this table/i);
  expect(explanation).toMatch(
    /(?:remov\w*|unpublish\w*)[^.]*(?:keep|preserv)[^.]*table/i,
  );
  const box = dialogElement.getBoundingClientRect();
  expect(box.left).toBeGreaterThanOrEqual(-0.5);
  expect(box.right).toBeLessThanOrEqual(360.5);
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(360);
  expect(await axeViolations(container)).toEqual([]);

  await userEvent.keyboard("{Escape}");
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(publish);
  });

  publish.focus();
  await userEvent.keyboard("{Enter}");
  dialog = within(await view.findByRole("dialog"));
  await fireEvent.input(dialog.getByLabelText("App name"), {
    target: { value: "Home Inventory" },
  });
  await fireEvent.click(dialog.getByRole("combobox", { name: "Icon" }));
  await fireEvent.click(dialog.getByRole("option", { name: /folder/i }));
  await fireEvent.click(
    dialog.getByRole("button", { name: /^Publish(?: (?:as )?app)?$/i }),
  );
  await waitFor(() => {
    expect(fake.apps).toHaveLength(2);
  });
  const published = fake.apps.find((app) => app.table_id === tableId);
  if (!published) throw new Error("the table was not published");
  expect(published.id).toMatch(
    /^stube:tables:app:[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/,
  );
  expect(published.name).toBe("Home Inventory");
  expect(published.icon).toBe("folder");
  const post = fake.sent.find(
    ({ method, path }) => method === "POST" && path === "/api/tables/v1/apps",
  );
  expect(post?.body).toEqual({
    table_id: tableId,
    name: "Home Inventory",
    icon: "folder",
  });
  expect(post?.headers.get("Idempotency-Key")).toBeTruthy();
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });

  const reads = (path: string) =>
    fake.sent.filter(
      ({ method, path: sent }) => method === "GET" && sent === path,
    ).length;
  const appLocal = localApp(published.id);
  const detailPath = `/api/tables/v1/apps/${appLocal}`;
  const detailBefore = reads(detailPath);
  cleanup();
  ({ container, view } = open(fake, appRoute(published.id)));
  await view.findByText("Drill");
  expect(view.getByRole("table", { name: "Inventory" })).toBeTruthy();
  await waitFor(() => {
    expect(reads(detailPath)).toBeGreaterThan(detailBefore);
  });
  const header = (name: string) =>
    [...container.querySelectorAll("thead th")].find(
      (cell) => cell.textContent.trim() === name,
    );
  expect(header("Name")?.checkVisibility()).toBe(true);
  expect(header("Price")?.checkVisibility()).toBe(false);
  expect(await axeViolations(container)).toEqual([]);
  await page.viewport(1100, 800);
  expect(header("Price")?.checkVisibility()).toBe(true);
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(1100);

  const listReads = () => reads("/api/tables/v1/apps");
  const listBefore = listReads();
  const listDetailBefore = reads(detailPath);
  cleanup();
  ({ container, view } = open(fake, `/table/${tableId}`));
  await view.findByText("Drill");
  await waitFor(() => {
    expect(listReads()).toBeGreaterThan(listBefore);
    expect(reads(detailPath)).toBeGreaterThan(listDetailBefore);
  });
  const remove = await view.findByRole("button", {
    name: "Remove app “Home Inventory”",
  });
  remove.focus();
  await fireEvent.click(remove);
  let confirm = within(await view.findByRole("dialog"));
  const confirmation = view.getByRole("dialog").textContent;
  expect(confirmation).toMatch(/table/i);
  expect(confirmation).toMatch(/shar/i);
  expect(confirmation).toMatch(/(?:stay|keep|preserv)/i);
  expect(
    confirm.getByRole("button", { name: "Remove app" }).matches(":disabled"),
  ).toBe(false);
  expect(fake.sent.some(({ method }) => method === "DELETE")).toBe(false);
  await fireEvent.click(confirm.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(remove);
  });
  expect(fake.apps.map((app) => app.id)).toContain(published.id);
  expect(fake.sent.some(({ method }) => method === "DELETE")).toBe(false);

  await fireEvent.click(remove);
  confirm = within(await view.findByRole("dialog"));
  await fireEvent.click(confirm.getByRole("button", { name: "Remove app" }));
  await waitFor(() => {
    expect(fake.apps.map((app) => app.id)).toEqual([gardenApp.id]);
  });
  const removal = fake.sent.find(
    ({ method, path }) => method === "DELETE" && path === detailPath,
  );
  expect(removal?.headers.get("Idempotency-Key")).toBeTruthy();
  expect(fake.rows.get(tableId)).toEqual([drill]);
  expect(fake.grants.get(tableId)).toEqual([
    { account_id: graceAccount, role: "editor" },
  ]);
  expect(
    await view.findByRole("button", { name: "Publish as app" }),
  ).toBeTruthy();

  cleanup();
  ({ container, view } = open(fake, appRoute(published.id)));
  await view.findByText("Not found");
  expect(view.queryByText("Drill")).toBeNull();
  expect(view.queryByRole("table")).toBeNull();
  expect(view.queryByRole("dialog")).toBeNull();

  cleanup();
  ({ view } = open(fake, `/table/${tableId}`));
  await view.findByText("Drill");
});

test("web_long_app_name_fits_compact_controls_and_confirmation_names_it", async () => {
  await page.viewport(390, 844);
  const longName =
    "Household-inventory-and-workshop-supplies-for-the-garden-and-garage-2026";
  const app: HouseholdApp = {
    id: "stube:tables:app:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b71",
    table_id: tableId,
    name: longName,
    icon: "grid",
  };
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  fake.apps = [app];
  const { container, view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  const remove = await view.findByRole("button", {
    name: `Remove app “${longName}”`,
  });
  expect(remove.textContent.trim()).toBe("Remove app");
  const removeBox = remove.getBoundingClientRect();
  expect(removeBox.left).toBeGreaterThanOrEqual(-0.5);
  expect(removeBox.right).toBeLessThanOrEqual(390.5);
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(390);
  await fireEvent.click(remove);
  const dialog = within(await view.findByRole("dialog"));
  expect(
    dialog.getByRole("heading", { name: `Remove app “${longName}”?` }),
  ).toBeTruthy();
  const dialogBox = view.getByRole("dialog").getBoundingClientRect();
  expect(dialogBox.left).toBeGreaterThanOrEqual(-0.5);
  expect(dialogBox.right).toBeLessThanOrEqual(390.5);
  expect(await axeViolations(container)).toEqual([]);
  await fireEvent.click(dialog.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
});

test("web_publication_changes_use_narrow_invalidation", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  const events: string[] = [];
  const visibility = () => events.push("visibility");
  const invalidated = () => events.push("invalidated");
  document.addEventListener("visibilitychange", visibility);
  window.addEventListener("stube:dynamic-apps-changed", invalidated);
  try {
    const { view } = open(fake, `/table/${tableId}`);
    await view.findByText("Drill");
    await fireEvent.click(
      await view.findByRole("button", { name: "Publish as app" }),
    );
    const publish = within(await view.findByRole("dialog"));
    await fireEvent.click(publish.getByRole("button", { name: "Publish" }));
    await view.findByRole("button", { name: "Remove app “Inventory”" });
    await fireEvent.click(
      view.getByRole("button", { name: "Remove app “Inventory”" }),
    );
    const remove = within(await view.findByRole("dialog"));
    await fireEvent.click(remove.getByRole("button", { name: "Remove app" }));
    await view.findByRole("button", { name: "Publish as app" });
    expect(events.filter((name) => name === "visibility")).toEqual([]);
    expect(events.filter((name) => name === "invalidated")).toHaveLength(2);
  } finally {
    document.removeEventListener("visibilitychange", visibility);
    window.removeEventListener("stube:dynamic-apps-changed", invalidated);
  }
});

test("web_owner_lookup_failure_is_unknown_and_retryable", async () => {
  const fake = new Fake();
  const app: HouseholdApp = {
    id: "stube:tables:app:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b31",
    table_id: tableId,
    name: "Inventory",
    icon: "grid",
  };
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  fake.apps = [app];
  let fail = true;
  let calls = 0;
  const { view } = open(
    fake,
    `/table/${tableId}`,
    (fetch) => async (path, init) => {
      if (path === "/api/tables/v1/apps") {
        calls += 1;
        if (fail)
          return problem(503, "urn:stube:problem:internal", "Unavailable");
      }
      return fetch(path, init);
    },
  );
  await view.findByText("Drill");
  const retry = await view.findByRole("button", {
    name: "Check published apps again",
  });
  expect(view.queryByRole("button", { name: "Publish as app" })).toBeNull();
  expect(view.queryByRole("button", { name: /remove app/i })).toBeNull();
  expect(calls).toBe(1);

  fail = false;
  await fireEvent.click(retry);
  await view.findByRole("button", { name: "Remove app “Inventory”" });
  expect(view.queryByRole("button", { name: "Publish as app" })).toBeNull();
});

test("web_pending_owner_lookup_is_not_unpublished", async () => {
  const fake = new Fake();
  const app: HouseholdApp = {
    id: "stube:tables:app:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b32",
    table_id: tableId,
    name: "Inventory",
    icon: "grid",
  };
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  fake.apps = [app];
  let resolveList: ((response: Response) => void) | undefined;
  const { view } = open(
    fake,
    `/table/${tableId}`,
    (fetch) => async (path, init) => {
      if (path === "/api/tables/v1/apps")
        return new Promise<Response>((resolve) => {
          resolveList = resolve;
        });
      return fetch(path, init);
    },
  );
  await view.findByText("Drill");
  await waitFor(() => {
    expect(resolveList).toBeDefined();
  });
  expect(
    view.getByRole("progressbar", { name: "Checking published apps" }),
  ).toBeTruthy();
  expect(view.queryByRole("button", { name: "Publish as app" })).toBeNull();
  expect(view.queryByRole("button", { name: /remove app/i })).toBeNull();

  const list = resolveList;
  if (!list) throw new Error("the apps list was not requested");
  list(
    Response.json({
      items: [{ id: app.id, name: app.name, icon: app.icon }],
    }),
  );
  await view.findByRole("button", { name: "Remove app “Inventory”" });
});

test("web_owner_lookup_validates_entries_and_fetches_bounded", async () => {
  await page.viewport(1100, 800);
  const fake = new Fake();
  const otherA = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b91";
  const otherB = "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b92";
  const appA: HouseholdApp = {
    id: "stube:tables:app:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b41",
    table_id: otherA,
    name: "Other A",
    icon: "grid",
  };
  const appB: HouseholdApp = {
    id: "stube:tables:app:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b42",
    table_id: tableId,
    name: "Inventory",
    icon: "folder",
  };
  const appC: HouseholdApp = {
    id: "stube:tables:app:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b43",
    table_id: otherB,
    name: "Other B",
    icon: "grid",
  };
  fake.tables = [
    inventory,
    { ...inventory, id: otherA, title: "Other A" },
    { ...inventory, id: otherB, title: "Other B" },
  ];
  fake.rows.set(tableId, [drill]);
  fake.apps = [appA, appB, appC];
  const requested: string[] = [];
  const releases: (() => void)[] = [];
  const { view } = open(
    fake,
    `/table/${tableId}`,
    (fetch) => async (path, init) => {
      if (path === "/api/tables/v1/apps")
        return Response.json({
          items: [
            {
              id: "stube:tables:app:../escape",
              name: "Malformed",
              icon: "grid",
            },
            { id: appA.id, name: appA.name, icon: appA.icon },
            { id: appB.id, name: appB.name, icon: appB.icon },
            { id: appC.id, name: appC.name, icon: appC.icon },
          ],
        });
      if (/^\/api\/tables\/v1\/apps\/[^/]+$/.test(path)) {
        requested.push(path);
        return new Promise<Response>((resolve, reject) => {
          releases.push(() => {
            fetch(path, init).then(resolve, reject);
          });
        });
      }
      return fetch(path, init);
    },
  );
  await view.findByText("Drill");
  await waitFor(() => {
    expect(requested).toEqual([`/api/tables/v1/apps/${localApp(appA.id)}`]);
  });
  expect(requested.some((path) => path.includes("escape"))).toBe(false);

  releases.shift()?.();
  await waitFor(() => {
    expect(requested).toEqual([
      `/api/tables/v1/apps/${localApp(appA.id)}`,
      `/api/tables/v1/apps/${localApp(appB.id)}`,
    ]);
  });
  releases.shift()?.();
  await view.findByRole("button", { name: "Remove app “Inventory”" });
  expect(requested).toHaveLength(2);
});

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

test("web_stale_owner_lookup_does_not_overwrite_newer_result", async () => {
  const fake = new Fake();
  const app: HouseholdApp = {
    id: "stube:tables:app:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6b61",
    table_id: tableId,
    name: "Inventory",
    icon: "grid",
  };
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  fake.apps = [app];
  const pending: ((response: Response) => void)[] = [];
  const { view } = open(
    fake,
    `/table/${tableId}`,
    (fetch) => async (path, init) => {
      if (path === "/api/tables/v1/apps")
        return new Promise<Response>((resolve) => {
          pending.push(resolve);
        });
      return fetch(path, init);
    },
  );
  await view.findByText("Drill");
  await waitFor(() => {
    expect(pending).toHaveLength(1);
  });
  document.dispatchEvent(new Event("visibilitychange"));
  await waitFor(() => {
    expect(pending).toHaveLength(2);
  });
  const newer = pending[1];
  const older = pending[0];
  if (!newer || !older) throw new Error("apps lists were not requested");
  newer(
    Response.json({
      items: [{ id: app.id, name: app.name, icon: app.icon }],
    }),
  );
  await view.findByRole("button", { name: "Remove app “Inventory”" });
  older(Response.json({ items: [] }));
  for (let i = 0; i < 8; i++) await Promise.resolve();
  expect(
    view.getByRole("button", { name: "Remove app “Inventory”" }),
  ).toBeTruthy();
  expect(view.queryByRole("button", { name: "Publish as app" })).toBeNull();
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
