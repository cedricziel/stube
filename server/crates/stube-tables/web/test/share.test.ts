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
  drill,
  graceAccount,
  heidiAccount,
  inventory,
  memberOf,
  problem,
  selfAccount,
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

function roster() {
  return [
    memberOf(selfAccount, "Test User", "test"),
    memberOf(graceAccount, "Grace", "grace"),
    memberOf(heidiAccount, "Heidi", "heidi"),
  ];
}

type View = ReturnType<typeof open>["view"];

async function pick(view: View, person: string, access?: string) {
  await fireEvent.click(view.getByRole("combobox", { name: "Person" }));
  await fireEvent.click(view.getByRole("option", { name: person }));
  if (access !== undefined) {
    await fireEvent.click(view.getByRole("combobox", { name: "Access" }));
    await fireEvent.click(view.getByRole("option", { name: access }));
  }
}

function memberPath(account: string) {
  return `/api/tables/v1/tables/${tableId}/members/${account}`;
}

const tablePath = `/api/tables/v1/tables/${tableId}`;
const membersPath = `${tablePath}/members`;

test("web_share_role_change_and_revoke", async () => {
  await page.viewport(1100, 800);
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  fake.members = roster();
  const { container, view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await fireEvent.click(view.getByRole("button", { name: "Share" }));
  const dialog = within(await view.findByRole("dialog"));
  await dialog.findByText("Only you can see this table.");
  await dialog.findByRole("combobox", { name: "Person" });

  await fireEvent.click(dialog.getByRole("combobox", { name: "Person" }));
  expect(view.queryByRole("option", { name: "Test User" })).toBeNull();
  await fireEvent.click(view.getByRole("option", { name: "Grace" }));
  await fireEvent.click(dialog.getByRole("combobox", { name: "Access" }));
  await fireEvent.click(view.getByRole("option", { name: "Editor" }));
  await fireEvent.click(dialog.getByRole("button", { name: "Share" }));

  const access = await dialog.findByRole("combobox", {
    name: "Access for Grace",
  });
  expect(access.textContent).toContain("Editor");
  const firstPut = fake.sent.find(
    ({ method, path }) => method === "PUT" && path === memberPath(graceAccount),
  );
  expect(firstPut?.body).toEqual({ role: "editor" });
  expect(firstPut?.headers.get("If-Match")).toBe('"4"');
  expect(firstPut?.headers.get("Idempotency-Key")).toBeTruthy();
  expect(
    fake.sent.filter(
      ({ method, path }) => method === "GET" && path === tablePath,
    ).length,
  ).toBeGreaterThan(0);
  expect(
    fake.sent.filter(
      ({ method, path }) => method === "GET" && path === membersPath,
    ).length,
  ).toBeGreaterThan(1);

  await fireEvent.click(access);
  await fireEvent.click(view.getByRole("option", { name: "Reader" }));
  await waitFor(() => {
    expect(
      fake.sent.filter(
        ({ method, path }) =>
          method === "PUT" && path === memberPath(graceAccount),
      ),
    ).toHaveLength(2);
  });
  const puts = fake.sent.filter(
    ({ method, path }) => method === "PUT" && path === memberPath(graceAccount),
  );
  expect(puts[1]?.body).toEqual({ role: "reader" });
  expect(puts[1]?.headers.get("If-Match")).toBe('"5"');
  expect(puts[1]?.headers.get("Idempotency-Key")).not.toBe(
    puts[0]?.headers.get("Idempotency-Key"),
  );
  await waitFor(() => {
    expect(fake.tables[0]?.revision).toBe(6);
    expect(
      dialog.getByRole("combobox", { name: "Access for Grace" }).textContent,
    ).toContain("Reader");
    expect(
      dialog
        .getByRole("button", { name: "Remove access for Grace" })
        .matches(":disabled"),
    ).toBe(false);
  });

  await fireEvent.click(
    dialog.getByRole("button", { name: "Remove access for Grace" }),
  );
  await dialog.findByText("Only you can see this table.");
  const removal = fake.sent.find(
    ({ method, path }) =>
      method === "DELETE" && path === memberPath(graceAccount),
  );
  expect(removal?.body).toBeUndefined();
  expect(removal?.headers.get("If-Match")).toBe('"6"');
  expect(removal?.headers.get("Idempotency-Key")).toBeTruthy();
  expect(removal?.headers.get("Idempotency-Key")).not.toBe(
    puts[1]?.headers.get("Idempotency-Key"),
  );
  expect(fake.tables[0]?.revision).toBe(7);
  expect(fake.grants.get(tableId)).toEqual([]);
  expect(await axeViolations(container)).toEqual([]);
});

test("web_share_retry_keeps_key_and_revision", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  fake.members = roster();
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await fireEvent.click(view.getByRole("button", { name: "Share" }));
  const dialog = within(await view.findByRole("dialog"));
  await dialog.findByRole("combobox", { name: "Person" });
  await pick(view, "Grace");

  fake.fail = problem(503, "urn:stube:problem:internal", "Unavailable");
  await fireEvent.click(dialog.getByRole("button", { name: "Share" }));
  await dialog.findByText(/Could not confirm/);
  const first = fake.sent.find(({ method }) => method === "PUT");
  expect(dialog.getByRole("button", { name: "Try again" })).toBeTruthy();
  expect(
    dialog
      .getByRole("combobox", { name: "Person" })
      .getAttribute("aria-disabled"),
  ).toBe("true");

  fake.fail = undefined;
  await fireEvent.click(dialog.getByRole("button", { name: "Try again" }));
  await dialog.findByRole("combobox", { name: "Access for Grace" });
  const puts = fake.sent.filter(
    ({ method, path }) => method === "PUT" && path === memberPath(graceAccount),
  );
  expect(puts).toHaveLength(2);
  expect(puts[1]?.headers.get("Idempotency-Key")).toBe(
    first?.headers.get("Idempotency-Key"),
  );
  expect(puts[1]?.headers.get("If-Match")).toBe('"4"');
  expect(puts[1]?.body).toEqual({ role: "reader" });
  expect(fake.tables[0]?.revision).toBe(5);
  expect(fake.grants.get(tableId)).toEqual([
    { account_id: graceAccount, role: "reader" },
  ]);
});

test("web_share_conflict_refreshes_detail_and_grants", async () => {
  await page.viewport(1100, 800);
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  fake.members = roster();
  fake.grants.set(tableId, [{ account_id: heidiAccount, role: "editor" }]);
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await fireEvent.click(view.getByRole("button", { name: "Share" }));
  const dialog = within(await view.findByRole("dialog"));
  await dialog.findByRole("combobox", { name: "Access for Heidi" });
  await dialog.findByRole("combobox", { name: "Person" });

  fake.tables = [{ ...inventory, revision: 5, title: "Inventory 2027" }];
  fake.grants.set(tableId, [{ account_id: heidiAccount, role: "reader" }]);

  await pick(view, "Grace", "Editor");
  const beforeDetail = fake.sent.filter(
    ({ method, path }) => method === "GET" && path === tablePath,
  ).length;
  const beforeMembers = fake.sent.filter(
    ({ method, path }) => method === "GET" && path === membersPath,
  ).length;
  await fireEvent.click(dialog.getByRole("button", { name: "Share" }));
  await dialog.findByText(/changed this table/i);
  expect(
    await dialog.findByRole("heading", { name: "Share “Inventory 2027”" }),
  ).toBeTruthy();
  await waitFor(() => {
    expect(
      fake.sent.filter(
        ({ method, path }) => method === "GET" && path === tablePath,
      ).length,
    ).toBeGreaterThan(beforeDetail);
    expect(
      fake.sent.filter(
        ({ method, path }) => method === "GET" && path === membersPath,
      ).length,
    ).toBeGreaterThan(beforeMembers);
  });
  const heidi = await dialog.findByRole("combobox", {
    name: "Access for Heidi",
  });
  expect(heidi.textContent).toContain("Reader");
  const first = fake.sent.find(
    ({ method, path }) => method === "PUT" && path === memberPath(graceAccount),
  );
  expect(first?.headers.get("If-Match")).toBe('"4"');

  await fireEvent.click(dialog.getByRole("button", { name: "Share" }));
  await dialog.findByRole("combobox", { name: "Access for Grace" });
  const puts = fake.sent.filter(
    ({ method, path }) => method === "PUT" && path === memberPath(graceAccount),
  );
  expect(puts).toHaveLength(2);
  expect(puts[1]?.headers.get("If-Match")).toBe('"5"');
  expect(puts[1]?.headers.get("Idempotency-Key")).not.toBe(
    first?.headers.get("Idempotency-Key"),
  );
  expect(puts[1]?.body).toEqual({ role: "editor" });
  expect(fake.grants.get(tableId)).toEqual([
    { account_id: graceAccount, role: "editor" },
    { account_id: heidiAccount, role: "reader" },
  ]);
});

test("web_share_denial_clears_grid_and_dialog", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  fake.members = roster();
  const { ctx, container, view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await fireEvent.click(view.getByRole("button", { name: "Share" }));
  const dialog = within(await view.findByRole("dialog"));
  await dialog.findByRole("combobox", { name: "Person" });
  await pick(view, "Grace");

  fake.denied = 403;
  await fireEvent.click(dialog.getByRole("button", { name: "Share" }));
  await view.findByText("Access revoked");
  expect(view.queryByRole("dialog")).toBeNull();
  expect(view.queryByText("Inventory")).toBeNull();
  expect(view.queryByText("Drill")).toBeNull();
  expect(container.textContent).not.toContain("Grace");
  expect(ctx.calls.navigate.at(-1)).toEqual({ path: "/", replace: true });
});

test("web_share_is_owner_only", async () => {
  const fake = new Fake();
  fake.tables = [{ ...inventory, role: "editor" }];
  fake.rows.set(tableId, [drill]);
  fake.members = roster();
  const first = open(fake, `/table/${tableId}`);
  await first.view.findByText("Drill");
  expect(first.view.queryByRole("button", { name: "Share" })).toBeNull();

  cleanup();
  fake.tables = [inventory];
  const second = open(fake, `/table/${tableId}`);
  await second.view.findByText("Drill");
  await fireEvent.click(second.view.getByRole("button", { name: "Share" }));
  const dialog = within(await second.view.findByRole("dialog"));
  expect(
    dialog.getByRole("heading", { name: "Share “Inventory”" }),
  ).toBeTruthy();
});

test("web_share_requires_person_and_resets_after_success", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  fake.members = roster();
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await fireEvent.click(view.getByRole("button", { name: "Share" }));
  const dialog = within(await view.findByRole("dialog"));
  await dialog.findByRole("combobox", { name: "Person" });
  const share = () => dialog.getByRole("button", { name: "Share" });
  expect(share().matches(":disabled")).toBe(true);

  await pick(view, "Grace", "Editor");
  expect(share().matches(":disabled")).toBe(false);
  await fireEvent.click(share());
  await dialog.findByRole("combobox", { name: "Access for Grace" });
  await waitFor(() => {
    expect(fake.tables[0]?.revision).toBe(5);
    const person = dialog.getByRole("combobox", { name: "Person" });
    expect(person.textContent).toContain("Choose person");
    expect(person.textContent).not.toContain("Heidi");
    expect(
      dialog.getByRole("combobox", { name: "Access" }).textContent,
    ).toContain("Reader");
    expect(share().matches(":disabled")).toBe(true);
  });
});

test("web_share_ignores_silent_base_refresh_while_open", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  fake.members = roster();
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await fireEvent.click(view.getByRole("button", { name: "Share" }));
  const dialog = within(await view.findByRole("dialog"));
  await dialog.findByRole("combobox", { name: "Person" });

  fake.tables = [{ ...inventory, revision: 5 }];
  fake.grants.set(tableId, [{ account_id: heidiAccount, role: "editor" }]);
  const reads = fake.sent.filter(
    ({ method, path }) => method === "GET" && path === tablePath,
  ).length;
  document.dispatchEvent(new Event("visibilitychange"));
  await waitFor(() => {
    expect(
      fake.sent.filter(
        ({ method, path }) => method === "GET" && path === tablePath,
      ).length,
    ).toBeGreaterThan(reads);
  });
  expect(view.getByRole("dialog")).toBeTruthy();
  expect(
    dialog.queryByRole("combobox", { name: "Access for Heidi" }),
  ).toBeNull();

  await pick(view, "Grace");
  await fireEvent.click(dialog.getByRole("button", { name: "Share" }));
  await dialog.findByText(/changed this table/i);
  await dialog.findByRole("combobox", { name: "Access for Heidi" });
  const puts = fake.sent.filter(
    ({ method, path }) => method === "PUT" && path === memberPath(graceAccount),
  );
  expect(puts).toHaveLength(1);
  expect(puts[0]?.headers.get("If-Match")).toBe('"4"');
  expect(fake.grants.get(tableId)).toEqual([
    { account_id: heidiAccount, role: "editor" },
  ]);

  await waitFor(() => {
    expect(
      dialog.getByRole("button", { name: "Share" }).matches(":disabled"),
    ).toBe(false);
  });
  await fireEvent.click(dialog.getByRole("button", { name: "Share" }));
  await dialog.findByRole("combobox", { name: "Access for Grace" });
  const retried = fake.sent.filter(
    ({ method, path }) => method === "PUT" && path === memberPath(graceAccount),
  );
  expect(retried).toHaveLength(2);
  expect(retried[1]?.headers.get("If-Match")).toBe('"5"');
  expect(fake.grants.get(tableId)).toEqual([
    { account_id: graceAccount, role: "reader" },
    { account_id: heidiAccount, role: "editor" },
  ]);
});

test("web_share_refresh_failure_hides_stale_grants_after_grant", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  fake.members = roster();
  const original = fake.fetch;
  let failRefresh = false;
  fake.fetch = async (input, init) => {
    const method = (init?.method ?? "GET").toUpperCase();
    const pathname = new URL(input, "https://stube.example").pathname;
    if (
      failRefresh &&
      method === "GET" &&
      (pathname === tablePath || pathname === membersPath)
    )
      throw new TypeError("Failed to fetch");
    const response = await original(input, init);
    if (method === "PUT") failRefresh = true;
    return response;
  };
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await fireEvent.click(view.getByRole("button", { name: "Share" }));
  const dialog = within(await view.findByRole("dialog"));
  await dialog.findByRole("combobox", { name: "Person" });
  await pick(view, "Grace");
  await fireEvent.click(dialog.getByRole("button", { name: "Share" }));

  const reload = await dialog.findByRole("button", { name: "Reload" });
  expect(dialog.queryByText("Only you can see this table.")).toBeNull();
  expect(dialog.queryByRole("combobox", { name: "Person" })).toBeNull();
  expect(dialog.queryByRole("button", { name: "Share" })).toBeNull();
  expect(
    dialog.queryByRole("combobox", { name: "Access for Grace" }),
  ).toBeNull();
  const puts = () =>
    fake.sent.filter(
      ({ method, path }) =>
        method === "PUT" && path === memberPath(graceAccount),
    );
  expect(puts()).toHaveLength(1);
  expect(fake.tables[0]?.revision).toBe(5);
  expect(fake.grants.get(tableId)).toEqual([
    { account_id: graceAccount, role: "reader" },
  ]);

  failRefresh = false;
  await fireEvent.click(reload);
  await dialog.findByRole("combobox", { name: "Access for Grace" });
  expect(dialog.queryByText("Only you can see this table.")).toBeNull();
  expect(dialog.queryByRole("button", { name: "Reload" })).toBeNull();
  expect(puts()).toHaveLength(1);
  expect(fake.tables[0]?.revision).toBe(5);
});

test("web_share_refresh_failure_hides_stale_grants_after_conflict", async () => {
  const fake = new Fake();
  fake.tables = [inventory];
  fake.rows.set(tableId, [drill]);
  fake.members = roster();
  fake.grants.set(tableId, [{ account_id: heidiAccount, role: "reader" }]);
  const original = fake.fetch;
  let failRefresh = false;
  fake.fetch = async (input, init) => {
    const method = (init?.method ?? "GET").toUpperCase();
    const pathname = new URL(input, "https://stube.example").pathname;
    if (
      failRefresh &&
      method === "GET" &&
      (pathname === tablePath || pathname === membersPath)
    )
      throw new TypeError("Failed to fetch");
    const response = await original(input, init);
    if (method === "PUT") failRefresh = true;
    return response;
  };
  const { view } = open(fake, `/table/${tableId}`);
  await view.findByText("Drill");
  await fireEvent.click(view.getByRole("button", { name: "Share" }));
  const dialog = within(await view.findByRole("dialog"));
  await dialog.findByRole("combobox", { name: "Access for Heidi" });
  await dialog.findByRole("combobox", { name: "Person" });

  fake.tables = [{ ...inventory, revision: 5, title: "Inventory 2027" }];
  fake.grants.set(tableId, [{ account_id: heidiAccount, role: "editor" }]);
  await pick(view, "Grace");
  await fireEvent.click(dialog.getByRole("button", { name: "Share" }));

  const reload = await dialog.findByRole("button", { name: "Reload" });
  expect(
    dialog.queryByRole("combobox", { name: "Access for Heidi" }),
  ).toBeNull();
  expect(dialog.queryByText("Only you can see this table.")).toBeNull();
  expect(dialog.queryByRole("combobox", { name: "Person" })).toBeNull();
  expect(dialog.queryByRole("button", { name: "Share" })).toBeNull();
  expect(dialog.queryByRole("button", { name: "Try again" })).toBeNull();
  const puts = () =>
    fake.sent.filter(
      ({ method, path }) =>
        method === "PUT" && path === memberPath(graceAccount),
    );
  expect(puts()).toHaveLength(1);

  failRefresh = false;
  await fireEvent.click(reload);
  const heidi = await dialog.findByRole("combobox", {
    name: "Access for Heidi",
  });
  expect(heidi.textContent).toContain("Editor");
  expect(
    await dialog.findByRole("heading", { name: "Share “Inventory 2027”" }),
  ).toBeTruthy();
  expect(dialog.queryByRole("button", { name: "Reload" })).toBeNull();
  expect(puts()).toHaveLength(1);
  expect(fake.tables[0]?.revision).toBe(5);
  expect(fake.grants.get(tableId)).toEqual([
    { account_id: heidiAccount, role: "editor" },
  ]);
});
