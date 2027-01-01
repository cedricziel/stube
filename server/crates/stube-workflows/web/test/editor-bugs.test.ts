import { fireEvent, waitFor } from "@testing-library/svelte";
import { afterEach, expect, test, vi } from "vitest";
import {
  bread,
  definition,
  milk,
  minField,
  nameField,
  pantry,
  problem,
  stockField,
  tableId,
} from "./fake.ts";
import {
  chooseField,
  closeAll,
  fillRule,
  household,
  open,
  pickTable,
} from "./household.ts";

afterEach(closeAll);

test("B1 resync during first load does not stick spinner", async () => {
  const fake = household();
  let release!: () => void;
  let held = false;
  fake.after = async ({ method, path }) => {
    if (!held && method === "GET" && path === "/api/tables/v1/tables") {
      held = true;
      return new Promise<Response>((resolve) => {
        release = () => {
          resolve(
            new Response(JSON.stringify({ items: [pantry] }), {
              status: 200,
              headers: { "Content-Type": "application/json" },
            }),
          );
        };
      });
    }
    return undefined;
  };
  const { view } = await open(fake, "/new");
  await waitFor(() => {
    expect(held).toBe(true);
  });
  fake.resync();
  release();
  expect(await view.findByRole("radio", { name: "Pantry" })).toBeTruthy();
  expect(view.queryByRole("progressbar")).toBeNull();
});

test("B2 reread overlapping a choice runs again", async () => {
  const fake = household();
  const { view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await fillRule(view);
  let release!: () => void;
  let held = false;
  fake.after = async ({ method, path }) => {
    if (!held && method === "GET" && path === "/api/tables/v1/tables") {
      held = true;
      return new Promise<Response>((resolve) => {
        release = () => {
          resolve(
            new Response(JSON.stringify({ items: [] }), {
              status: 200,
              headers: { "Content-Type": "application/json" },
            }),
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
  await chooseField(view, "Stock field", "Minimum");
  fake.tables = [];
  release();
  expect(
    await view.findByText("You can no longer see this table. Choose again."),
  ).toBeTruthy();
});

test("B3 list losing change rights is cleared", async () => {
  const fake = household();
  const { view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await fillRule(view);
  const list = fake.lists[0];
  if (!list) throw new Error("list missing");
  fake.lists = [{ ...list, can_change: false }];
  fake.resync();
  expect(
    await view.findByText(
      "You can no longer see this shopping list. Choose again.",
    ),
  ).toBeTruthy();
  expect(view.queryByRole("radio", { name: "Shopping" })).toBeNull();
  expect(
    view.getByRole("button", { name: "Turn on rule" }).hasAttribute("disabled"),
  ).toBe(true);
});

test("B4 unanswered create can retry and leave after reread", async () => {
  const fake = household();
  let dropped = false;
  fake.after = ({ method, path }) => {
    if (!dropped && method === "POST" && path === "/api/workflows/v1/rules") {
      dropped = true;
      return "drop";
    }
    return undefined;
  };
  const { view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await fillRule(view);
  await fireEvent.click(view.getByRole("button", { name: "Turn on rule" }));
  await view.findByText("Could not confirm. Try again: it happens only once.");
  fake.tables = [];
  fake.resync();
  await view.findByText("You can no longer see this table. Choose again.");
  const retry = view.getByRole("button", { name: "Try again" });
  expect(retry.hasAttribute("disabled")).toBe(false);
  expect(
    view.getByRole("button", { name: "Cancel" }).hasAttribute("disabled"),
  ).toBe(false);
  await fireEvent.click(retry);
  await view.findByRole("heading", { name: "Workflows" });
  const creates = fake.sent.filter(
    ({ method, path }) =>
      method === "POST" && path === "/api/workflows/v1/rules",
  );
  expect(creates).toHaveLength(2);
  expect(creates[1]?.headers.get("Idempotency-Key")).toBe(
    creates[0]?.headers.get("Idempotency-Key"),
  );
  expect(creates[1]?.body).toEqual(creates[0]?.body);
  expect(fake.rules).toHaveLength(1);
  expect(await view.findByRole("listitem")).toBeTruthy();
});

test("B4 unanswered create can be cancelled and list shows state", async () => {
  const fake = household();
  let dropped = false;
  fake.after = ({ method, path }) => {
    if (!dropped && method === "POST" && path === "/api/workflows/v1/rules") {
      dropped = true;
      return "drop";
    }
    return undefined;
  };
  const { view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await fillRule(view);
  await fireEvent.click(view.getByRole("button", { name: "Turn on rule" }));
  await view.findByText("Could not confirm. Try again: it happens only once.");
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await view.findByRole("heading", { name: "Workflows" });
  await waitFor(() => {
    expect(view.getByRole("listitem").textContent).toContain("Off");
  });
});

test("B5 too old create leaves for list without a second rule", async () => {
  const fake = household();
  let dropped = false;
  fake.after = ({ method, path }) => {
    if (!dropped && method === "POST" && path === "/api/workflows/v1/rules") {
      dropped = true;
      return "drop";
    }
    return undefined;
  };
  let now = 1_000_000;
  const spy = vi.spyOn(Date, "now").mockImplementation(() => now);
  try {
    const { view } = await open(fake, "/new");
    await view.findByRole("heading", { name: "Set up a rule" });
    await fillRule(view);
    await fireEvent.click(view.getByRole("button", { name: "Turn on rule" }));
    await view.findByText(
      "Could not confirm. Try again: it happens only once.",
    );
    now += 24 * 60 * 60 * 1000;
    await fireEvent.click(view.getByRole("button", { name: "Try again" }));
    await view.findByRole("heading", { name: "Workflows" });
    expect(
      await view.findByText(
        "This attempt is too old to repeat. Check the list for its state.",
      ),
    ).toBeTruthy();
    expect(
      fake.sent.filter(
        ({ method, path }) =>
          method === "POST" && path === "/api/workflows/v1/rules",
      ),
    ).toHaveLength(1);
  } finally {
    spy.mockRestore();
  }
});

test("B6 missing numbers omit brackets", async () => {
  const fake = household();
  fake.rows.set(tableId, [
    {
      ...bread,
      cells: {
        [nameField]: { kind: "text", value: "Bread" },
        [stockField]: { kind: "decimal", value: "1" },
        [minField]: { kind: "decimal", value: "" },
      },
    },
  ]);
  const { container, view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await fillRule(view, { row: "Bread" });
  expect(
    view.getByText("When Stock of Bread falls below Minimum"),
  ).toBeTruthy();
  expect(
    view.getByText("Fill in both number values in the row first."),
  ).toBeTruthy();
  expect(container.textContent).not.toContain("(now");
});

test("B7 editor without Tables or Tasks explains and hides empty groups", async () => {
  const tablesOff = household();
  tablesOff.before = ({ method, path }) =>
    method === "GET" && path === "/api/tables/v1/tables"
      ? problem(403, "urn:stube:problem:forbidden", "Forbidden")
      : undefined;
  const first = await open(tablesOff, "/new");
  expect(
    await first.view.findByText(
      "Workflows needs Tables. Ask an admin to turn it on, or check your access.",
    ),
  ).toBeTruthy();
  expect(first.view.queryByRole("radiogroup", { name: "Table" })).toBeNull();
  expect(first.view.queryByRole("heading", { name: "Row" })).toBeNull();
  expect(
    first.view.queryByRole("combobox", { name: "Stock field" }),
  ).toBeNull();
  await closeAll();

  const tasksOff = household();
  tasksOff.before = ({ method, path }) =>
    method === "GET" && path === "/api/tasks/v1/lists"
      ? problem(403, "urn:stube:problem:forbidden", "Forbidden")
      : undefined;
  const second = await open(tasksOff, "/new");
  expect(
    await second.view.findByText(
      "Workflows needs Tasks. Ask an admin to turn it on, or check your access.",
    ),
  ).toBeTruthy();
  expect(
    second.view.queryByRole("radiogroup", { name: "Shopping list" }),
  ).toBeNull();
  expect(second.view.queryByRole("radio", { name: "Shopping" })).toBeNull();
  await closeAll();

  const noTables = household();
  noTables.tables = [];
  const third = await open(noTables, "/new");
  expect(
    await third.view.findByText(
      "Create a table in Tables with two number fields.",
    ),
  ).toBeTruthy();
  expect(third.view.queryByRole("radiogroup", { name: "Table" })).toBeNull();
  await closeAll();

  const waiting = await open(household(), "/new");
  await waiting.view.findByRole("radio", { name: "Pantry" });
  expect(waiting.view.queryByRole("heading", { name: "Row" })).toBeNull();
  expect(waiting.view.queryByRole("combobox", { name: "Row" })).toBeNull();
  expect(
    waiting.view.queryByRole("combobox", { name: "Stock field" }),
  ).toBeNull();
  await pickTable(waiting.view);
  expect(
    await waiting.view.findByRole("heading", { name: "Row" }),
  ).toBeTruthy();
  expect(
    await waiting.view.findByRole("combobox", { name: "Row" }),
  ).toBeTruthy();
});

test("web_create_enable_refused_returns_to_list_with_notice", async () => {
  const fake = household();
  fake.before = ({ method, path }) =>
    method === "POST" && path.endsWith("/enable")
      ? problem(400, "urn:stube:problem:validation", "Validation failed")
      : undefined;
  const { view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await fillRule(view);
  await fireEvent.click(view.getByRole("button", { name: "Turn on rule" }));
  await view.findByRole("heading", { name: "Workflows" });
  expect(
    await view.findByText(
      "The rule is saved but off. Check the fields and try again.",
    ),
  ).toBeTruthy();
  expect(
    fake.sent.filter(
      ({ method, path }) =>
        method === "POST" && path === "/api/workflows/v1/rules",
    ),
  ).toHaveLength(1);
  expect(
    fake.sent.filter(
      ({ method, path }) => method === "POST" && path.endsWith("/enable"),
    ),
  ).toHaveLength(1);
  expect((await view.findByRole("listitem")).textContent).toContain("Off");
});

test("web_create_enable_unanswered_returns_to_list_with_notice", async () => {
  const fake = household();
  let dropped = false;
  fake.after = ({ method, path }) => {
    if (!dropped && method === "POST" && path.endsWith("/enable")) {
      dropped = true;
      return "drop";
    }
    return undefined;
  };
  const { view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await fillRule(view);
  await fireEvent.click(view.getByRole("button", { name: "Turn on rule" }));
  await view.findByRole("heading", { name: "Workflows" });
  expect(
    await view.findByText(
      "The rule is saved. Turning it on could not be confirmed, so check whether it is on.",
    ),
  ).toBeTruthy();
  expect(
    fake.sent.filter(
      ({ method, path }) =>
        method === "POST" && path === "/api/workflows/v1/rules",
    ),
  ).toHaveLength(1);
  await waitFor(() => {
    expect(view.getByRole("listitem").textContent).toContain("On");
  });
});

test("web_lost_create_answer_repeats_same_key_and_body", async () => {
  const fake = household();
  let dropped = false;
  fake.after = ({ method, path }) => {
    if (!dropped && method === "POST" && path === "/api/workflows/v1/rules") {
      dropped = true;
      return "drop";
    }
    return undefined;
  };
  const { view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await fillRule(view);
  await fireEvent.click(view.getByRole("button", { name: "Turn on rule" }));
  expect(
    await view.findByText(
      "Could not confirm. Try again: it happens only once.",
    ),
  ).toBeTruthy();
  expect(
    (await view.findByRole<HTMLInputElement>("radio", { name: "Pantry" }))
      .disabled,
  ).toBe(true);
  await fireEvent.click(view.getByRole("button", { name: "Try again" }));
  await view.findByRole("heading", { name: "Workflows" });
  const creates = fake.sent.filter(
    ({ method, path }) =>
      method === "POST" && path === "/api/workflows/v1/rules",
  );
  expect(creates).toHaveLength(2);
  expect(creates[1]?.headers.get("Idempotency-Key")).toBe(
    creates[0]?.headers.get("Idempotency-Key"),
  );
  expect(creates[1]?.body).toEqual(creates[0]?.body);
  expect(creates[0]?.body).toEqual(definition());
  expect(fake.rules).toHaveLength(1);
  expect(await view.findByText("Rule turned on.")).toBeTruthy();
  await waitFor(() => {
    expect(view.getByRole("listitem").textContent).toContain("On");
  });
});

test("web_definition_change_gets_new_key_and_field_error", async () => {
  const fake = household();
  let refused = false;
  fake.before = ({ method, path }) => {
    if (!refused && method === "POST" && path === "/api/workflows/v1/rules") {
      refused = true;
      return problem(400, "urn:stube:problem:validation", "Validation failed", {
        errors: [
          {
            pointer: "/label",
            detail: "Use 1 to 200 characters without control characters.",
          },
        ],
      });
    }
    return undefined;
  };
  const { view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await fillRule(view);
  await fireEvent.click(view.getByRole("button", { name: "Turn on rule" }));
  expect((await view.findByRole("alert")).textContent).toContain(
    "Check the fields and try again.",
  );
  const item = view.getByLabelText<HTMLInputElement>("Item");
  expect(item.getAttribute("aria-invalid")).toBe("true");
  expect(
    view.getByText("Use 1 to 200 characters without control characters."),
  ).toBeTruthy();
  await fireEvent.input(item, { target: { value: "Oat milk" } });
  await fireEvent.click(view.getByRole("button", { name: "Turn on rule" }));
  await view.findByRole("heading", { name: "Workflows" });
  const creates = fake.sent.filter(
    ({ method, path }) =>
      method === "POST" && path === "/api/workflows/v1/rules",
  );
  expect(creates).toHaveLength(2);
  expect((creates[0]?.body as { label: string }).label).toBe("Milk");
  expect((creates[1]?.body as { label: string }).label).toBe("Oat milk");
  expect(creates[1]?.headers.get("Idempotency-Key")).not.toBe(
    creates[0]?.headers.get("Idempotency-Key"),
  );
  expect(fake.rules).toHaveLength(1);
  expect(fake.rules[0]?.label).toBe("Oat milk");
});

test("R3 quiet reread overtaking first load shows problem", async () => {
  const fake = household();
  let held = false;
  let release!: () => void;
  let tablesCalls = 0;
  fake.before = ({ method, path }) => {
    if (method === "GET" && path === "/api/tables/v1/tables") {
      tablesCalls++;
      if (tablesCalls >= 2)
        return problem(500, "urn:stube:problem:internal", "Server down");
    }
    return undefined;
  };
  fake.after = ({ method, path }) => {
    if (!held && method === "GET" && path === "/api/tables/v1/tables") {
      held = true;
      return new Promise<Response>((resolve) => {
        release = () => {
          resolve(
            new Response(JSON.stringify({ items: [pantry] }), {
              status: 200,
              headers: { "Content-Type": "application/json" },
            }),
          );
        };
      });
    }
    return undefined;
  };
  const { view } = await open(fake, "/new");
  await waitFor(() => {
    expect(held).toBe(true);
  });
  fake.resync();
  await waitFor(() => {
    expect(tablesCalls).toBeGreaterThanOrEqual(2);
  });
  release();
  expect(await view.findByText("Server down")).toBeTruthy();
  expect(
    view.queryByText("Create a table in Tables with two number fields."),
  ).toBeNull();
});

test("R3 quiet reread success clears failed first load", async () => {
  const fake = household();
  let failed = false;
  fake.before = ({ method, path }) => {
    if (!failed && method === "GET" && path === "/api/tables/v1/tables") {
      failed = true;
      return problem(500, "urn:stube:problem:internal", "Server down");
    }
    return undefined;
  };
  const { view } = await open(fake, "/new");
  expect(await view.findByText("Server down")).toBeTruthy();
  fake.resync();
  expect(await view.findByRole("radio", { name: "Pantry" })).toBeTruthy();
  expect(view.queryByText("Server down")).toBeNull();
});

test("R4 temporary row read failure keeps shown row", async () => {
  const fake = household();
  fake.rows.set(tableId, [milk, bread]);
  const { view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await fillRule(view);
  expect(view.getByRole("combobox", { name: "Row" }).textContent).toContain(
    "Milk",
  );
  fake.rows.set(tableId, [bread]);
  fake.before = ({ method, path }) => {
    if (
      method === "GET" &&
      path === `/api/tables/v1/tables/${tableId}/rows/${milk.id}`
    )
      return problem(500, "urn:stube:problem:internal", "Temporary failure");
    return undefined;
  };
  fake.resync();
  await waitFor(() => {
    expect(
      fake.sent.some(
        ({ method, path }) =>
          method === "GET" &&
          path === `/api/tables/v1/tables/${tableId}/rows/${milk.id}`,
      ),
    ).toBe(true);
  });
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(view.getByRole("combobox", { name: "Row" }).textContent).toContain(
    "Milk",
  );
  expect(
    view.getByText("When Stock of Milk falls below Minimum (now 5, minimum 2)"),
  ).toBeTruthy();
  expect(view.getByLabelText<HTMLInputElement>("Item").value).toBe("Milk");
  await fireEvent.click(view.getByRole("combobox", { name: "Row" }));
  expect(await view.findByRole("option", { name: "Milk" })).toBeTruthy();
  expect(view.getByRole("option", { name: "Bread" })).toBeTruthy();
});
