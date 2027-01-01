import { fireEvent, waitFor, within } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import {
  definition,
  listId,
  minField,
  milk,
  pantry,
  privateList,
  problem,
  rule,
  ruleId,
  secondRuleId,
  shopping,
  stockField,
  tableId,
} from "./fake.ts";
import { closeAll, household, open } from "./household.ts";

afterEach(closeAll);

test("web_launcher_lists_and_switches_rules", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 4 })];
  fake.rows.set(tableId, [
    {
      ...milk,
      cells: {
        ...milk.cells,
        [stockField]: { kind: "decimal", value: "7" },
        [minField]: { kind: "decimal", value: "3" },
      },
    },
  ]);
  const { view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  const item = within(await view.findByRole("listitem"));
  expect(item.getByText("Milk")).toBeTruthy();
  expect(item.getByText("Pantry → Shopping")).toBeTruthy();
  expect(item.getByText("Off")).toBeTruthy();

  await fireEvent.click(item.getByRole("button", { name: "Turn on" }));
  const dialog = within(
    await view.findByRole("dialog", { name: "Turn on rule" }),
  );
  expect(
    dialog.getByText(
      "When Stock of Milk falls below Minimum (now 7, minimum 3)",
    ),
  ).toBeTruthy();
  expect(dialog.getByText("Milk is added to Shopping.")).toBeTruthy();
  expect(
    dialog.getByText(
      "Everyone in this household except guests can see this list.",
    ),
  ).toBeTruthy();
  expect(
    dialog.getByText(
      "Nothing is added now. It happens each time the stock falls from the minimum or more to below it.",
    ),
  ).toBeTruthy();

  await fireEvent.click(dialog.getByRole("button", { name: "Turn on rule" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  await waitFor(() => {
    expect(item.getByText("On")).toBeTruthy();
  });
  const enable = fake.sent.find(
    ({ method, path }) =>
      method === "POST" && path === `/api/workflows/v1/rules/${ruleId}/enable`,
  );
  expect(enable?.body).toEqual(definition());
  expect(enable?.headers.get("If-Match")).toBe('"4"');
  expect(enable?.headers.get("Idempotency-Key")).toBeTruthy();
  expect(
    fake.sent.some(
      ({ method, path }) =>
        method === "GET" && path === `/api/workflows/v1/rules/${ruleId}`,
    ),
  ).toBe(true);

  await fireEvent.click(item.getByRole("button", { name: "Turn off" }));
  await waitFor(() => {
    expect(item.getByText("Off")).toBeTruthy();
  });
  expect(
    await view.findByText(
      "Rule turned off. Additions that were still waiting are cancelled.",
    ),
  ).toBeTruthy();
  const disable = fake.sent.find(
    ({ method, path }) =>
      method === "POST" && path === `/api/workflows/v1/rules/${ruleId}/disable`,
  );
  expect(disable?.headers.get("If-Match")).toBe('"5"');
  expect(disable?.headers.get("Idempotency-Key")).toBeTruthy();
  expect(disable?.body).toBeUndefined();
  expect(item.getByRole("button", { name: "Turn on" })).toBeTruthy();
});

test("web_revoked_rule_clears", async () => {
  const fake = household();
  fake.rules = [rule({ label: "Secret milk", revision: 3, enabled: true })];
  const { container, view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  expect(await view.findByText("Secret milk")).toBeTruthy();

  fake.tables = [];
  fake.lists = [];
  fake.rules = [
    {
      id: `stube:workflows:rule:${ruleId}`,
      revision: 4,
      enabled: true,
      available: false,
    },
  ];
  fake.resync();
  expect(
    await view.findByText(
      "You can no longer see the table or list of this rule.",
    ),
  ).toBeTruthy();
  for (const hidden of [
    "Secret milk",
    "Pantry",
    "Shopping",
    ruleId,
    "stube:workflows",
  ])
    expect(container.textContent).not.toContain(hidden);
  const item = within(view.getByRole("listitem"));
  expect(item.getByText("On")).toBeTruthy();
  expect(item.queryByRole("button", { name: "Turn on" })).toBeNull();
  await fireEvent.click(item.getByRole("button", { name: "Turn off" }));
  await waitFor(() => {
    expect(item.getByText("Off")).toBeTruthy();
  });
  const disable = fake.sent.find(
    ({ method, path }) =>
      method === "POST" && path === `/api/workflows/v1/rules/${ruleId}/disable`,
  );
  expect(disable?.headers.get("If-Match")).toBe('"4"');
  expect(disable?.headers.get("Idempotency-Key")).toBeTruthy();
});

test("web_rule_names_fall_back_and_lists_page", async () => {
  const fake = household();
  fake.tables = [];
  fake.lists = [privateList, shopping];
  fake.listPageLimit = 1;
  fake.rules = [rule()];
  const { container, view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  expect(
    await view.findByText("a table you cannot see → Shopping"),
  ).toBeTruthy();
  for (const id of [tableId, listId, ruleId, "stube:"])
    expect(container.textContent).not.toContain(id);
  expect(
    fake.sent.some(
      ({ method, path, search }) =>
        method === "GET" &&
        path === "/api/tasks/v1/lists" &&
        search.get("cursor") === "1",
    ),
  ).toBe(true);

  fake.tables = [pantry];
  fake.lists = [];
  fake.resync();
  expect(
    await view.findByText("Pantry → a shopping list you cannot see"),
  ).toBeTruthy();
  expect(container.textContent).not.toContain(listId);
});

test("web_rule_list_pages_and_quiet_reread_keeps_pages", async () => {
  const fake = household();
  fake.rulePageLimit = 1;
  fake.rules = [
    rule(),
    rule(
      { id: `stube:workflows:rule:${secondRuleId}`, label: "Bread" },
      definition({ label: "Bread" }),
    ),
  ];
  const { view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  await fireEvent.click(
    await view.findByRole("button", { name: "Load more rules" }),
  );
  await waitFor(() => {
    expect(view.getAllByRole("listitem")).toHaveLength(2);
  });
  const cursorReads = () =>
    fake.sent.filter(
      ({ method, path, search }) =>
        method === "GET" &&
        path === "/api/workflows/v1/rules" &&
        search.get("cursor") === "1",
    ).length;
  expect(cursorReads()).toBe(1);
  fake.resync();
  await waitFor(() => {
    expect(cursorReads()).toBe(2);
  });
  await waitFor(() => {
    expect(view.getAllByRole("listitem")).toHaveLength(2);
  });
  expect(view.getByText("Bread")).toBeTruthy();
});

test("web_rules_load_more_clears_when_reload_overtakes", async () => {
  const fake = household();
  fake.rulePageLimit = 1;
  fake.rules = [
    rule(),
    rule(
      { id: `stube:workflows:rule:${secondRuleId}`, label: "Bread" },
      definition({ label: "Bread" }),
    ),
  ];
  const { view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  const button = await view.findByRole<HTMLButtonElement>("button", {
    name: "Load more rules",
  });
  let held = false;
  let release!: () => void;
  fake.after = ({ method, path, search }) => {
    if (
      !held &&
      method === "GET" &&
      path === "/api/workflows/v1/rules" &&
      search.get("cursor") === "1"
    ) {
      held = true;
      return new Promise<Response>((resolve) => {
        release = () => {
          resolve(
            new Response(JSON.stringify({ items: [], next_cursor: null }), {
              status: 200,
              headers: { "Content-Type": "application/json" },
            }),
          );
        };
      });
    }
    return undefined;
  };
  await fireEvent.click(button);
  await waitFor(() => {
    expect(held).toBe(true);
  });
  const reads = () =>
    fake.sent.filter(
      ({ method, path, search }) =>
        method === "GET" &&
        path === "/api/workflows/v1/rules" &&
        search.get("cursor") === null,
    ).length;
  const before = reads();
  fake.resync();
  await waitFor(() => {
    expect(reads()).toBeGreaterThan(before);
  });
  await waitFor(() => {
    const current = view.getByRole<HTMLButtonElement>("button", {
      name: "Load more rules",
    });
    expect(current.hasAttribute("aria-busy")).toBe(false);
    expect(current.disabled).toBe(false);
  });
  release();
});

test("web_list_stale_turn_off_reloads", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 1, enabled: true })];
  fake.before = ({ method, path }) => {
    if (
      method === "POST" &&
      path.endsWith("/disable") &&
      fake.rules[0]?.revision === 1
    )
      fake.rules = [{ ...fake.rules[0], revision: 2, enabled: false }];
    return undefined;
  };
  const { view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  const item = within(await view.findByRole("listitem"));
  const before = fake.sent.filter(
    ({ method, path }) =>
      method === "GET" && path === "/api/workflows/v1/rules",
  ).length;
  await fireEvent.click(item.getByRole("button", { name: "Turn off" }));
  expect(
    await view.findByText(
      "The rule changed meanwhile. Its new state is shown.",
    ),
  ).toBeTruthy();
  await waitFor(() => {
    expect(item.getByText("Off")).toBeTruthy();
  });
  expect(
    fake.sent.filter(
      ({ method, path }) =>
        method === "GET" && path === "/api/workflows/v1/rules",
    ).length,
  ).toBeGreaterThan(before);
});

test("web_empty_list_offers_new_rule", async () => {
  const fake = household();
  fake.rules = [];
  const { view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  expect(await view.findByText("No rules yet")).toBeTruthy();
  expect(
    view.getByText("Set up a rule to add a shopping item when stock runs low."),
  ).toBeTruthy();
  expect(view.getByRole("button", { name: "New rule" })).toBeTruthy();
});

test("web_list_error_retries", async () => {
  const fake = household();
  fake.rules = [rule()];
  let failed = false;
  fake.before = ({ method, path }) => {
    if (!failed && method === "GET" && path === "/api/workflows/v1/rules") {
      failed = true;
      return problem(500, "urn:stube:problem:internal", "Server down");
    }
    return undefined;
  };
  const { view } = await open(fake, "/");
  expect(await view.findByText("Server down")).toBeTruthy();
  await fireEvent.click(view.getByRole("button", { name: "Try again" }));
  expect(await view.findByText("Milk")).toBeTruthy();
});
