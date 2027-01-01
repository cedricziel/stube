import { fireEvent, waitFor, within } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import {
  bread,
  breadRowId,
  definition,
  milk,
  problem,
  rule,
  ruleId,
  tableId,
} from "./fake.ts";
import { chooseField, closeAll, household, open } from "./household.ts";

afterEach(closeAll);

const editRoute = (id = ruleId) => `/rule/${id}/edit`;

async function openMenu(
  view: Awaited<ReturnType<typeof open>>["view"],
  name = "Milk",
) {
  const button = await view.findByRole("button", {
    name: `More actions for ${name}`,
  });
  await fireEvent.click(button);
  return button;
}

async function startEdit(
  view: Awaited<ReturnType<typeof open>>["view"],
  name = "Milk",
) {
  await openMenu(view, name);
  await fireEvent.click(await view.findByRole("menuitem", { name: "Change" }));
  await view.findByRole("heading", { name: "Change rule" });
}

async function waitReady(
  view: Awaited<ReturnType<typeof open>>["view"],
  review = "When Stock of Milk falls below Minimum (now 5, minimum 2)",
) {
  await waitFor(() => {
    expect(view.getByText(review)).toBeTruthy();
  });
}

test("web_edit_discloses_cancelled_work", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true, revision: 5 })];
  const { view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  await startEdit(view);
  const dialog = within(
    await view.findByRole("dialog", { name: "Change rule" }),
  );
  expect(
    dialog.getByText(
      "To change this rule, it is turned off first. Additions that are still waiting are cancelled.",
    ),
  ).toBeTruthy();
  const cancel = dialog.getByRole("button", { name: "Cancel" });
  await waitFor(() => {
    expect(document.activeElement).toBe(cancel);
  });
  expect(
    fake.sent.some(
      ({ method, path }) =>
        method === "POST" &&
        path === `/api/workflows/v1/rules/${ruleId}/disable`,
    ),
  ).toBe(false);
  await fireEvent.click(cancel);
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(view.getByRole("heading", { name: "Workflows" })).toBeTruthy();
  expect(within(view.getByRole("listitem")).getByText("On")).toBeTruthy();
  expect(fake.rules[0]?.enabled).toBe(true);

  await startEdit(view);
  const again = within(
    await view.findByRole("dialog", { name: "Change rule" }),
  );
  await fireEvent.click(
    again.getByRole("button", { name: "Turn off and change" }),
  );
  await view.findByRole("heading", { name: "Change rule" });
  const disables = fake.sent.filter(
    ({ method, path }) =>
      method === "POST" && path === `/api/workflows/v1/rules/${ruleId}/disable`,
  );
  expect(disables).toHaveLength(1);
  expect(disables[0]?.headers.get("If-Match")).toBe('"5"');
  expect(disables[0]?.headers.get("Idempotency-Key")).toBeTruthy();
  expect(disables[0]?.body).toBeUndefined();
  expect(fake.rules[0]?.enabled).toBe(false);
  await waitFor(() => {
    expect(view.getByLabelText<HTMLInputElement>("Item").value).toBe("Milk");
  });
});

test("web_edit_off_rule_opens_editor_directly", async () => {
  const fake = household();
  fake.rules = [rule({ available: true, enabled: false })];
  const { view } = await open(fake, "/");
  await startEdit(view);
  expect(view.queryByRole("dialog")).toBeNull();
  expect(
    fake.sent.some(
      ({ method, path }) =>
        method === "POST" &&
        path === `/api/workflows/v1/rules/${ruleId}/disable`,
    ),
  ).toBe(false);
  await waitFor(() => {
    expect(view.getByLabelText<HTMLInputElement>("Item").value).toBe("Milk");
  });
});

test("web_edit_sends_exact_put_and_enable", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 3 })];
  const { view } = await open(fake, "/");
  await startEdit(view);
  const heading = await view.findByRole("heading", { name: "Change rule" });
  await waitReady(view);
  await waitFor(() => {
    expect(document.activeElement).toBe(heading);
  });
  expect(
    view.getByRole<HTMLInputElement>("radio", { name: "Pantry" }).checked,
  ).toBe(true);
  expect(
    view.getByRole("combobox", { name: "Stock field" }).textContent,
  ).toContain("Stock");
  expect(
    view.getByRole("combobox", { name: "Minimum field" }).textContent,
  ).toContain("Minimum");
  expect(
    view.getByRole<HTMLInputElement>("radio", { name: "Shopping" }).checked,
  ).toBe(true);
  expect(
    view.getByText("When Stock of Milk falls below Minimum (now 5, minimum 2)"),
  ).toBeTruthy();
  await fireEvent.input(view.getByLabelText("Item"), {
    target: { value: "Oat milk" },
  });
  expect(view.getByText("Oat milk is added to Shopping.")).toBeTruthy();
  await fireEvent.click(view.getByRole("button", { name: "Save and turn on" }));
  await view.findByRole("heading", { name: "Workflows" });
  expect(await view.findByText("Rule turned on.")).toBeTruthy();
  const puts = fake.sent.filter(
    ({ method, path }) =>
      method === "PUT" && path === `/api/workflows/v1/rules/${ruleId}`,
  );
  expect(puts).toHaveLength(1);
  expect(puts[0]?.body).toEqual(definition({ label: "Oat milk" }));
  expect(puts[0]?.headers.get("If-Match")).toBe('"3"');
  const putKey = puts[0]?.headers.get("Idempotency-Key");
  expect(putKey).toBeTruthy();
  const enables = fake.sent.filter(
    ({ method, path }) =>
      method === "POST" && path === `/api/workflows/v1/rules/${ruleId}/enable`,
  );
  expect(enables).toHaveLength(1);
  expect(enables[0]?.body).toEqual(definition({ label: "Oat milk" }));
  expect(enables[0]?.headers.get("If-Match")).toBe('"4"');
  expect(enables[0]?.headers.get("Idempotency-Key")).toBeTruthy();
  expect(enables[0]?.headers.get("Idempotency-Key")).not.toBe(putKey);
  expect(fake.rules[0]?.label).toBe("Oat milk");
  expect(fake.rules[0]?.enabled).toBe(true);
  await waitFor(() => {
    const item = view.getByRole("listitem");
    expect(item.textContent).toContain("Oat milk");
    expect(item.textContent).toContain("On");
  });
});

test("web_edit_save_leave_off_sends_only_put", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 2 })];
  const { view } = await open(fake, editRoute());
  await view.findByRole("heading", { name: "Change rule" });
  await waitReady(view);
  await fireEvent.input(view.getByLabelText("Item"), {
    target: { value: "Oat milk" },
  });
  await fireEvent.click(
    await view.findByRole("button", { name: "Save and leave off" }),
  );
  await view.findByRole("heading", { name: "Workflows" });
  expect(await view.findByText("Rule saved. It is off.")).toBeTruthy();
  const puts = fake.sent.filter(
    ({ method, path }) =>
      method === "PUT" && path === `/api/workflows/v1/rules/${ruleId}`,
  );
  expect(puts).toHaveLength(1);
  expect(puts[0]?.body).toEqual(definition({ label: "Oat milk" }));
  expect(puts[0]?.headers.get("If-Match")).toBe('"2"');
  expect(puts[0]?.headers.get("Idempotency-Key")).toBeTruthy();
  expect(
    fake.sent.some(
      ({ method, path }) =>
        method === "POST" &&
        path === `/api/workflows/v1/rules/${ruleId}/enable`,
    ),
  ).toBe(false);
  expect(fake.rules[0]?.label).toBe("Oat milk");
  expect(fake.rules[0]?.enabled).toBe(false);
  const item = await view.findByRole("listitem");
  expect(item.textContent).toContain("Oat milk");
  expect(item.textContent).toContain("Off");
});

test("web_edit_unchanged_sends_no_put", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 4 })];
  const { view } = await open(fake, editRoute());
  await view.findByRole("heading", { name: "Change rule" });
  await waitReady(view);
  await fireEvent.click(
    await view.findByRole("button", { name: "Save and leave off" }),
  );
  await view.findByRole("heading", { name: "Workflows" });
  expect(
    fake.sent.some(
      ({ method, path }) =>
        method === "PUT" && path === `/api/workflows/v1/rules/${ruleId}`,
    ),
  ).toBe(false);
  expect(
    fake.sent.some(
      ({ method, path }) =>
        method === "POST" &&
        path === `/api/workflows/v1/rules/${ruleId}/enable`,
    ),
  ).toBe(false);
  expect(fake.rules[0]?.revision).toBe(4);

  await startEdit(view);
  await waitReady(view);
  await fireEvent.click(view.getByRole("button", { name: "Save and turn on" }));
  await view.findByRole("heading", { name: "Workflows" });
  expect(await view.findByText("Rule turned on.")).toBeTruthy();
  expect(
    fake.sent.some(
      ({ method, path }) =>
        method === "PUT" && path === `/api/workflows/v1/rules/${ruleId}`,
    ),
  ).toBe(false);
  const enables = fake.sent.filter(
    ({ method, path }) =>
      method === "POST" && path === `/api/workflows/v1/rules/${ruleId}/enable`,
  );
  expect(enables).toHaveLength(1);
  expect(enables[0]?.body).toEqual(definition());
  expect(enables[0]?.headers.get("If-Match")).toBe('"4"');
  expect(enables[0]?.headers.get("Idempotency-Key")).toBeTruthy();
  expect(fake.rules[0]?.enabled).toBe(true);
});

test("web_edit_loads_chosen_row_outside_first_page", async () => {
  const fake = household();
  fake.rowPageLimit = 1;
  fake.rows.set(tableId, [milk, bread]);
  fake.rules = [
    rule(
      { label: "Bread" },
      definition({
        row_id: `stube:tables:record:${breadRowId}`,
        label: "Bread",
      }),
    ),
  ];
  const { view } = await open(fake, editRoute());
  await view.findByRole("heading", { name: "Change rule" });
  await waitFor(() => {
    expect(view.getByRole("combobox", { name: "Row" }).textContent).toContain(
      "Bread",
    );
  });
  expect(view.getByLabelText<HTMLInputElement>("Item").value).toBe("Bread");
  expect(
    view.getByText(
      "When Stock of Bread falls below Minimum (now 1, minimum 2)",
    ),
  ).toBeTruthy();
  expect(
    fake.sent.some(
      ({ method, path }) =>
        method === "GET" &&
        path === `/api/tables/v1/tables/${tableId}/rows/${breadRowId}`,
    ),
  ).toBe(true);
  await chooseField(view, "Row", "Milk");
  expect(view.getByLabelText<HTMLInputElement>("Item").value).toBe("Bread");
  expect(
    view.getByText("When Stock of Milk falls below Minimum (now 5, minimum 2)"),
  ).toBeTruthy();
  expect(view.getByText("Bread is added to Shopping.")).toBeTruthy();
});

test("web_edit_clears_gone_values_and_announces", async () => {
  const noList = household();
  noList.lists = [];
  noList.rules = [rule()];
  const first = await open(noList, editRoute());
  await first.view.findByRole("heading", { name: "Change rule" });
  expect(
    await first.view.findByText(
      "You can no longer see this shopping list. Choose again.",
    ),
  ).toBeTruthy();
  expect(first.view.queryByRole("radio", { name: "Shopping" })).toBeNull();
  expect(
    first.view
      .getByRole("button", { name: "Save and turn on" })
      .hasAttribute("disabled"),
  ).toBe(true);
  await closeAll();

  const noRow = household();
  noRow.rows.set(tableId, []);
  noRow.rules = [rule()];
  const second = await open(noRow, editRoute());
  await second.view.findByRole("heading", { name: "Change rule" });
  expect(
    await second.view.findByText(
      "You can no longer see this row. Choose again.",
    ),
  ).toBeTruthy();
  expect(second.view.queryByRole("combobox", { name: "Row" })).toBeNull();
  expect(second.view.getByLabelText<HTMLInputElement>("Item").value).toBe(
    "Milk",
  );
  expect(
    second.view
      .getByRole("button", { name: "Save and turn on" })
      .hasAttribute("disabled"),
  ).toBe(true);
  await closeAll();

  const noTable = household();
  noTable.tables = [];
  noTable.rules = [rule()];
  const third = await open(noTable, editRoute());
  await third.view.findByRole("heading", { name: "Change rule" });
  expect(
    await third.view.findByText(
      "You can no longer see this table. Choose again.",
    ),
  ).toBeTruthy();
  expect(third.view.queryByRole("radio", { name: "Pantry" })).toBeNull();
  expect(third.view.getByLabelText<HTMLInputElement>("Item").value).toBe(
    "Milk",
  );
  expect(
    third.view
      .getByRole("button", { name: "Save and turn on" })
      .hasAttribute("disabled"),
  ).toBe(true);
});

test("web_edit_route_validates_id_and_unknown_rule", async () => {
  const fake = household();
  fake.rules = [rule()];
  const invalid = await open(fake, "/rule/not-a-uuid/edit");
  expect(
    await invalid.view.findByRole("heading", { name: "Workflows" }),
  ).toBeTruthy();
  expect(
    await invalid.view.findByText(
      "You can no longer see the table or list of this rule.",
    ),
  ).toBeTruthy();
  expect(
    invalid.view.queryByRole("heading", { name: "Change rule" }),
  ).toBeNull();
  await closeAll();

  const unknown = household();
  const missing = await open(
    unknown,
    editRoute("0193a4f2-7c1e-7b3a-9f00-4d2c1a7e6d99"),
  );
  expect(
    await missing.view.findByRole("heading", { name: "Workflows" }),
  ).toBeTruthy();
  expect(
    await missing.view.findByText(
      "You can no longer see the table or list of this rule.",
    ),
  ).toBeTruthy();
  await closeAll();

  const hidden = household();
  hidden.rules = [];
  const gone = await open(hidden, editRoute());
  expect(
    await gone.view.findByRole("heading", { name: "Workflows" }),
  ).toBeTruthy();
  expect(
    await gone.view.findByText(
      "You can no longer see the table or list of this rule.",
    ),
  ).toBeTruthy();
});

test("web_edit_route_on_enabled_rule_asks_first", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true, revision: 2 })];
  const { view } = await open(fake, editRoute());
  const dialog = within(
    await view.findByRole("dialog", { name: "Change rule" }),
  );
  expect(
    dialog.getByText(
      "To change this rule, it is turned off first. Additions that are still waiting are cancelled.",
    ),
  ).toBeTruthy();
  await fireEvent.click(dialog.getByRole("button", { name: "Cancel" }));
  await view.findByRole("heading", { name: "Workflows" });
  expect(fake.rules[0]?.enabled).toBe(true);
  await closeAll();

  const confirmed = household();
  confirmed.rules = [rule({ enabled: true, revision: 2 })];
  const second = await open(confirmed, editRoute());
  const ask = within(
    await second.view.findByRole("dialog", { name: "Change rule" }),
  );
  await fireEvent.click(
    ask.getByRole("button", { name: "Turn off and change" }),
  );
  await second.view.findByRole("heading", { name: "Change rule" });
  await waitReady(second.view);
  expect(confirmed.rules[0]?.enabled).toBe(false);
});

test("web_edit_conflict_keeps_draft_and_use_my_version", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 1 })];
  const { view } = await open(fake, editRoute());
  await view.findByRole("heading", { name: "Change rule" });
  await waitReady(view);
  await fireEvent.input(view.getByLabelText("Item"), {
    target: { value: "Oat milk" },
  });
  fake.rules = [
    rule({ revision: 2, label: "Other" }, definition({ label: "Other" })),
  ];
  await fireEvent.click(view.getByRole("button", { name: "Save and turn on" }));
  expect(
    await view.findByText("This rule was changed somewhere else."),
  ).toBeTruthy();
  expect(view.getByLabelText<HTMLInputElement>("Item").value).toBe("Oat milk");
  expect(view.getByRole("button", { name: "Use my version" })).toBeTruthy();
  expect(
    view.getByRole("button", { name: "Load the newer rule" }),
  ).toBeTruthy();
  const firstPut = fake.sent.filter(
    ({ method, path }) =>
      method === "PUT" && path === `/api/workflows/v1/rules/${ruleId}`,
  );
  expect(firstPut).toHaveLength(1);
  await fireEvent.click(view.getByRole("button", { name: "Use my version" }));
  await view.findByRole("heading", { name: "Workflows" });
  expect(await view.findByText("Rule turned on.")).toBeTruthy();
  const puts = fake.sent.filter(
    ({ method, path }) =>
      method === "PUT" && path === `/api/workflows/v1/rules/${ruleId}`,
  );
  expect(puts).toHaveLength(2);
  expect(puts[1]?.headers.get("If-Match")).toBe('"2"');
  expect(puts[1]?.headers.get("Idempotency-Key")).not.toBe(
    puts[0]?.headers.get("Idempotency-Key"),
  );
  expect(puts[1]?.body).toEqual(definition({ label: "Oat milk" }));
  const enables = fake.sent.filter(
    ({ method, path }) =>
      method === "POST" && path === `/api/workflows/v1/rules/${ruleId}/enable`,
  );
  expect(enables).toHaveLength(1);
  expect(enables[0]?.headers.get("If-Match")).toBe('"3"');
  expect(enables[0]?.body).toEqual(definition({ label: "Oat milk" }));
  expect(fake.rules[0]?.label).toBe("Oat milk");
  expect(fake.rules[0]?.enabled).toBe(true);
});

test("web_edit_conflict_load_newer_rule", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 1 })];
  const { view } = await open(fake, editRoute());
  await view.findByRole("heading", { name: "Change rule" });
  await waitReady(view);
  await fireEvent.input(view.getByLabelText("Item"), {
    target: { value: "Oat milk" },
  });
  fake.rules = [
    rule({ revision: 2, label: "Newer" }, definition({ label: "Newer" })),
  ];
  await fireEvent.click(
    view.getByRole("button", { name: "Save and leave off" }),
  );
  await view.findByText("This rule was changed somewhere else.");
  await fireEvent.click(
    view.getByRole("button", { name: "Load the newer rule" }),
  );
  await waitFor(() => {
    expect(view.getByLabelText<HTMLInputElement>("Item").value).toBe("Newer");
  });
  await waitFor(() => {
    expect(view.getByText("Newer is added to Shopping.")).toBeTruthy();
  });
  expect(view.queryByRole("button", { name: "Use my version" })).toBeNull();
  await fireEvent.input(view.getByLabelText("Item"), {
    target: { value: "Loaded again" },
  });
  await fireEvent.click(
    view.getByRole("button", { name: "Save and leave off" }),
  );
  await view.findByRole("heading", { name: "Workflows" });
  expect(await view.findByText("Rule saved. It is off.")).toBeTruthy();
  const puts = fake.sent.filter(
    ({ method, path }) =>
      method === "PUT" && path === `/api/workflows/v1/rules/${ruleId}`,
  );
  expect(puts).toHaveLength(2);
  expect(puts[1]?.headers.get("If-Match")).toBe('"2"');
  expect(puts[1]?.body).toEqual(definition({ label: "Loaded again" }));
});

test("web_edit_conflict_use_my_version_when_rule_now_on", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 1 })];
  const { view } = await open(fake, editRoute());
  await view.findByRole("heading", { name: "Change rule" });
  await waitReady(view);
  await fireEvent.input(view.getByLabelText("Item"), {
    target: { value: "Oat milk" },
  });
  fake.rules = [
    rule(
      { revision: 2, enabled: true, label: "Other" },
      definition({ label: "Other" }),
    ),
  ];
  await fireEvent.click(
    view.getByRole("button", { name: "Save and leave off" }),
  );
  await view.findByText("This rule was changed somewhere else.");
  await fireEvent.click(view.getByRole("button", { name: "Use my version" }));
  await view.findByRole("heading", { name: "Workflows" });
  expect(
    await view.findByText("This rule is now on. Its new state is shown."),
  ).toBeTruthy();
  expect(
    fake.sent.filter(
      ({ method, path }) =>
        method === "PUT" && path === `/api/workflows/v1/rules/${ruleId}`,
    ),
  ).toHaveLength(1);
  expect(
    fake.sent.filter(
      ({ method, path }) =>
        method === "POST" &&
        path === `/api/workflows/v1/rules/${ruleId}/enable`,
    ),
  ).toHaveLength(0);
  await waitFor(() => {
    expect(within(view.getByRole("listitem")).getByText("On")).toBeTruthy();
  });
});

test("web_edit_lost_put_answer_repeats_same_request", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 1 })];
  let dropped = false;
  fake.after = ({ method, path }) => {
    if (
      !dropped &&
      method === "PUT" &&
      path === `/api/workflows/v1/rules/${ruleId}`
    ) {
      dropped = true;
      return "drop";
    }
    return undefined;
  };
  const { view } = await open(fake, editRoute());
  await view.findByRole("heading", { name: "Change rule" });
  await waitReady(view);
  await fireEvent.input(view.getByLabelText("Item"), {
    target: { value: "Oat milk" },
  });
  await fireEvent.click(view.getByRole("button", { name: "Save and turn on" }));
  expect(
    await view.findByText(
      "Could not confirm. Try again: it happens only once.",
    ),
  ).toBeTruthy();
  expect(
    view.getByRole<HTMLInputElement>("radio", { name: "Pantry" }).disabled,
  ).toBe(true);
  await fireEvent.click(view.getByRole("button", { name: "Try again" }));
  await view.findByRole("heading", { name: "Workflows" });
  expect(await view.findByText("Rule turned on.")).toBeTruthy();
  const puts = fake.sent.filter(
    ({ method, path }) =>
      method === "PUT" && path === `/api/workflows/v1/rules/${ruleId}`,
  );
  expect(puts).toHaveLength(2);
  expect(puts[1]?.headers.get("Idempotency-Key")).toBe(
    puts[0]?.headers.get("Idempotency-Key"),
  );
  expect(puts[1]?.headers.get("If-Match")).toBe('"1"');
  expect(puts[1]?.body).toEqual(puts[0]?.body);
  expect(puts[0]?.body).toEqual(definition({ label: "Oat milk" }));
  const enables = fake.sent.filter(
    ({ method, path }) =>
      method === "POST" && path === `/api/workflows/v1/rules/${ruleId}/enable`,
  );
  expect(enables).toHaveLength(1);
  expect(enables[0]?.headers.get("If-Match")).toBe('"2"');
  expect(enables[0]?.body).toEqual(definition({ label: "Oat milk" }));
});

test("web_edit_lost_put_answer_for_save_off_repeats", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 1 })];
  let dropped = false;
  fake.after = ({ method, path }) => {
    if (
      !dropped &&
      method === "PUT" &&
      path === `/api/workflows/v1/rules/${ruleId}`
    ) {
      dropped = true;
      return "drop";
    }
    return undefined;
  };
  const { view } = await open(fake, editRoute());
  await view.findByRole("heading", { name: "Change rule" });
  await waitReady(view);
  await fireEvent.input(view.getByLabelText("Item"), {
    target: { value: "Oat milk" },
  });
  await fireEvent.click(
    view.getByRole("button", { name: "Save and leave off" }),
  );
  expect(
    await view.findByText(
      "Could not confirm. Try again: it happens only once.",
    ),
  ).toBeTruthy();
  await fireEvent.click(view.getByRole("button", { name: "Try again" }));
  await view.findByRole("heading", { name: "Workflows" });
  expect(await view.findByText("Rule saved. It is off.")).toBeTruthy();
  const puts = fake.sent.filter(
    ({ method, path }) =>
      method === "PUT" && path === `/api/workflows/v1/rules/${ruleId}`,
  );
  expect(puts).toHaveLength(2);
  expect(puts[1]?.headers.get("Idempotency-Key")).toBe(
    puts[0]?.headers.get("Idempotency-Key"),
  );
  expect(puts[1]?.body).toEqual(puts[0]?.body);
  expect(
    fake.sent.some(
      ({ method, path }) =>
        method === "POST" &&
        path === `/api/workflows/v1/rules/${ruleId}/enable`,
    ),
  ).toBe(false);
  expect(fake.rules[0]?.label).toBe("Oat milk");
});

test("web_edit_access_loss_returns_stopped", async () => {
  const fake = household();
  fake.rules = [rule()];
  const { view } = await open(fake, editRoute());
  await view.findByRole("heading", { name: "Change rule" });
  await waitReady(view);
  fake.rules = [];
  fake.resync();
  await view.findByRole("heading", { name: "Workflows" });
  expect(
    await view.findByText(
      "You can no longer see the table or list of this rule.",
    ),
  ).toBeTruthy();
  expect(view.queryByRole("heading", { name: "Change rule" })).toBeNull();
  await closeAll();

  const denied = household();
  denied.rules = [rule()];
  const second = await open(denied, editRoute());
  await second.view.findByRole("heading", { name: "Change rule" });
  await waitReady(second.view);
  await fireEvent.input(second.view.getByLabelText("Item"), {
    target: { value: "Oat milk" },
  });
  denied.rules = [];
  await fireEvent.click(
    second.view.getByRole("button", { name: "Save and leave off" }),
  );
  await second.view.findByRole("heading", { name: "Workflows" });
  expect(
    await second.view.findByText(
      "You can no longer see the table or list of this rule.",
    ),
  ).toBeTruthy();
  expect(
    second.view.queryByRole("heading", { name: "Change rule" }),
  ).toBeNull();
});

test("web_edit_put_hidden_target_keeps_draft_and_clears_choice", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 1 })];
  const { view } = await open(fake, editRoute());
  await view.findByRole("heading", { name: "Change rule" });
  await waitReady(view);
  await fireEvent.input(view.getByLabelText("Item"), {
    target: { value: "Oat milk" },
  });
  fake.lists = [];
  await fireEvent.click(
    view.getByRole("button", { name: "Save and leave off" }),
  );
  expect(
    await view.findByRole("heading", { name: "Change rule" }),
  ).toBeTruthy();
  expect(await view.findByText("That is no longer available.")).toBeTruthy();
  expect(
    await view.findByText(
      "You can no longer see this shopping list. Choose again.",
    ),
  ).toBeTruthy();
  expect(view.queryByRole("radio", { name: "Shopping" })).toBeNull();
  expect(
    view.queryByText("You can no longer see the table or list of this rule."),
  ).toBeNull();
  expect(view.getByLabelText<HTMLInputElement>("Item").value).toBe("Oat milk");
  expect(
    view.getByRole<HTMLInputElement>("radio", { name: "Pantry" }).checked,
  ).toBe(true);
  expect(
    view
      .getByRole("button", { name: "Save and leave off" })
      .hasAttribute("disabled"),
  ).toBe(true);
  expect(fake.rules).toHaveLength(1);
});

test("web_edit_put_denied_keeps_editor_when_rule_available", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 1 })];
  fake.before = ({ method, path }) =>
    method === "PUT" && path === `/api/workflows/v1/rules/${ruleId}`
      ? problem(403, "urn:stube:problem:forbidden", "Forbidden")
      : undefined;
  const { view } = await open(fake, editRoute());
  await view.findByRole("heading", { name: "Change rule" });
  await waitReady(view);
  await fireEvent.input(view.getByLabelText("Item"), {
    target: { value: "Oat milk" },
  });
  await fireEvent.click(
    view.getByRole("button", { name: "Save and leave off" }),
  );
  expect(await view.findByRole("alert")).toBeTruthy();
  expect(view.getByRole("alert").textContent).toContain(
    "You can no longer do that.",
  );
  expect(view.queryByRole("heading", { name: "Change rule" })).toBeTruthy();
  expect(
    view.queryByText("You can no longer see the table or list of this rule."),
  ).toBeNull();
  expect(view.getByLabelText<HTMLInputElement>("Item").value).toBe("Oat milk");
});

test("web_edit_change_keeps_answer_when_reread_during_turn_off", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true, revision: 2 })];
  let held = false;
  let release!: () => void;
  fake.before = ({ method, path }) => {
    if (
      !held &&
      method === "POST" &&
      path === `/api/workflows/v1/rules/${ruleId}/disable`
    ) {
      held = true;
      return new Promise<undefined>((resolve) => {
        release = () => {
          resolve(undefined);
        };
      });
    }
    return undefined;
  };
  const { view } = await open(fake, editRoute());
  const dialog = within(
    await view.findByRole("dialog", { name: "Change rule" }),
  );
  const reads = () =>
    fake.sent.filter(
      ({ method, path }) =>
        method === "GET" && path === `/api/workflows/v1/rules/${ruleId}`,
    ).length;
  await fireEvent.click(
    dialog.getByRole("button", { name: "Turn off and change" }),
  );
  await waitFor(() => {
    expect(held).toBe(true);
  });
  const before = reads();
  fake.focusAgain();
  await new Promise((resolve) => setTimeout(resolve, 30));
  expect(reads()).toBe(before);
  release();
  await view.findByRole("heading", { name: "Change rule" });
  await waitFor(() => {
    expect(reads()).toBeGreaterThan(before);
  });
  expect(view.queryByRole("dialog")).toBeNull();
  expect(fake.rules[0]?.enabled).toBe(false);
});

test("web_edit_change_dialog_closes_when_access_ends", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true, revision: 2 })];
  const { view } = await open(fake, "/");
  await startEdit(view);
  await view.findByRole("dialog", { name: "Change rule" });
  fake.rules = [];
  fake.resync();
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(
    await view.findByText(
      "You can no longer see the table or list of this rule.",
    ),
  ).toBeTruthy();
  expect(
    fake.sent.some(
      ({ method, path }) =>
        method === "POST" &&
        path === `/api/workflows/v1/rules/${ruleId}/disable`,
    ),
  ).toBe(false);
});

test("web_edit_late_answer_is_ignored", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 1 })];
  let held = false;
  let release!: () => void;
  fake.after = ({ method, path }) => {
    if (
      !held &&
      method === "PUT" &&
      path === `/api/workflows/v1/rules/${ruleId}`
    ) {
      held = true;
      return new Promise<Response>((resolve) => {
        release = () => {
          resolve(
            new Response(
              JSON.stringify(rule({ revision: 2, label: "Oat milk" })),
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
  const { view, ctx } = await open(fake, editRoute());
  await view.findByRole("heading", { name: "Change rule" });
  await waitReady(view);
  await fireEvent.input(view.getByLabelText("Item"), {
    target: { value: "Oat milk" },
  });
  await fireEvent.click(view.getByRole("button", { name: "Save and turn on" }));
  await waitFor(() => {
    expect(held).toBe(true);
  });
  ctx.window.close();
  await waitFor(() => {
    expect(ctx.signal.aborted).toBe(true);
  });
  release();
  await new Promise((resolve) => setTimeout(resolve, 30));
  expect(
    fake.sent.some(
      ({ method, path }) =>
        method === "POST" &&
        path === `/api/workflows/v1/rules/${ruleId}/enable`,
    ),
  ).toBe(false);
  expect(ctx.calls.navigate).toEqual([]);
});
