import { fireEvent, waitFor, within } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import { definition, problem, rule, ruleId, secondRuleId } from "./fake.ts";
import { closeAll, household, open } from "./household.ts";

afterEach(closeAll);

async function openDelete(
  view: Awaited<ReturnType<typeof open>>["view"],
  name = "Milk",
) {
  const button = await view.findByRole("button", {
    name: `More actions for ${name}`,
  });
  await fireEvent.click(button);
  await fireEvent.click(await view.findByRole("menuitem", { name: "Delete" }));
  return within(await view.findByRole("dialog", { name: "Delete rule?" }));
}

test("web_delete_asks_first", async () => {
  const fake = household();
  fake.rules = [rule({ enabled: true, revision: 3 })];
  const { view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  const dialog = await openDelete(view);
  expect(dialog.getByText("Milk")).toBeTruthy();
  expect(dialog.getByText("Shopping")).toBeTruthy();
  expect(
    dialog.getByText(
      "Additions that are still waiting are cancelled. Items already on the list stay. This cannot be undone.",
    ),
  ).toBeTruthy();
  expect(dialog.getByText("Its history is deleted too.")).toBeTruthy();
  const cancel = dialog.getByRole("button", { name: "Cancel" });
  await waitFor(() => {
    expect(document.activeElement).toBe(cancel);
  });
  expect(fake.sent.some(({ method }) => method === "DELETE")).toBe(false);
  await fireEvent.click(cancel);
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(fake.rules).toHaveLength(1);
  expect(view.getByText("Milk")).toBeTruthy();

  const confirm = await openDelete(view);
  await fireEvent.click(confirm.getByRole("button", { name: "Delete rule" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(await view.findByText("Rule deleted.")).toBeTruthy();
  const deletes = fake.sent.filter(
    ({ method, path }) =>
      method === "DELETE" && path === `/api/workflows/v1/rules/${ruleId}`,
  );
  expect(deletes).toHaveLength(1);
  expect(deletes[0]?.headers.get("If-Match")).toBe('"3"');
  expect(deletes[0]?.headers.get("Idempotency-Key")).toBeTruthy();
  expect(deletes[0]?.body).toBeUndefined();
  expect(fake.rules).toHaveLength(0);
  await waitFor(() => {
    expect(document.activeElement).toBe(
      view.getByRole("button", { name: "New rule" }),
    );
  });
});

test("web_delete_unavailable_rule_but_not_change_it", async () => {
  const fake = household();
  fake.rules = [
    {
      id: `stube:workflows:rule:${ruleId}`,
      revision: 4,
      enabled: true,
      available: false,
    },
  ];
  const { container, view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  const menu = await view.findByRole("button", {
    name: "More actions for Rule without a name",
  });
  await fireEvent.click(menu);
  const change = await view.findByRole<HTMLButtonElement>("menuitem", {
    name: "Change",
  });
  expect(change.disabled).toBe(true);
  await fireEvent.click(view.getByRole("menuitem", { name: "Delete" }));
  const dialog = within(
    await view.findByRole("dialog", { name: "Delete rule?" }),
  );
  expect(
    dialog.getByText("You can no longer see the table or list of this rule."),
  ).toBeTruthy();
  expect(
    dialog.getByText(
      "Additions that are still waiting are cancelled. Items already on the list stay. This cannot be undone.",
    ),
  ).toBeTruthy();
  expect(dialog.getByText("Its history is deleted too.")).toBeTruthy();
  expect(container.textContent).not.toContain("Secret milk");
  await fireEvent.click(dialog.getByRole("button", { name: "Delete rule" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(await view.findByText("Rule deleted.")).toBeTruthy();
  const deletes = fake.sent.filter(({ method }) => method === "DELETE");
  expect(deletes).toHaveLength(1);
  expect(deletes[0]?.headers.get("If-Match")).toBe('"4"');
  expect(fake.rules).toHaveLength(0);
});

test("web_delete_conflict_closes_and_reloads", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 1 })];
  const { view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  const dialog = await openDelete(view);
  fake.rules = [rule({ revision: 2 })];
  const reads = () =>
    fake.sent.filter(
      ({ method, path }) =>
        method === "GET" && path === "/api/workflows/v1/rules",
    ).length;
  const before = reads();
  await fireEvent.click(dialog.getByRole("button", { name: "Delete rule" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(
    await view.findByText(
      "The rule changed meanwhile. Its new state is shown.",
    ),
  ).toBeTruthy();
  await waitFor(() => {
    expect(reads()).toBeGreaterThan(before);
  });
  expect(fake.rules).toHaveLength(1);
});

test("web_delete_lost_answer_repeats_same_key", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 2 })];
  let dropped = false;
  fake.after = ({ method, path }) => {
    if (
      !dropped &&
      method === "DELETE" &&
      path === `/api/workflows/v1/rules/${ruleId}`
    ) {
      dropped = true;
      return "drop";
    }
    return undefined;
  };
  const { view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  const dialog = await openDelete(view);
  await fireEvent.click(dialog.getByRole("button", { name: "Delete rule" }));
  expect(
    await dialog.findByText(
      "Could not confirm. Try again: it happens only once.",
    ),
  ).toBeTruthy();
  expect(
    dialog.getByRole("button", { name: "Cancel" }).hasAttribute("disabled"),
  ).toBe(false);
  await fireEvent.click(dialog.getByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(await view.findByText("Rule deleted.")).toBeTruthy();
  const deletes = fake.sent.filter(
    ({ method, path }) =>
      method === "DELETE" && path === `/api/workflows/v1/rules/${ruleId}`,
  );
  expect(deletes).toHaveLength(2);
  expect(deletes[1]?.headers.get("Idempotency-Key")).toBe(
    deletes[0]?.headers.get("Idempotency-Key"),
  );
  expect(deletes[1]?.headers.get("If-Match")).toBe('"2"');
  expect(deletes[1]?.body).toBeUndefined();
  expect(fake.rules).toHaveLength(0);
});

test("web_delete_404_after_lost_answer_counts_deleted", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 2 })];
  let dropped = false;
  fake.before = ({ method, path }) => {
    if (
      !dropped &&
      method === "DELETE" &&
      path === `/api/workflows/v1/rules/${ruleId}`
    ) {
      dropped = true;
      return "drop";
    }
    return undefined;
  };
  const { view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  const dialog = await openDelete(view);
  await fireEvent.click(dialog.getByRole("button", { name: "Delete rule" }));
  await dialog.findByText(
    "Could not confirm. Try again: it happens only once.",
  );
  fake.rules = [];
  await fireEvent.click(dialog.getByRole("button", { name: "Try again" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(await view.findByText("Rule deleted.")).toBeTruthy();
  const deletes = fake.sent.filter(
    ({ method, path }) =>
      method === "DELETE" && path === `/api/workflows/v1/rules/${ruleId}`,
  );
  expect(deletes).toHaveLength(2);
  expect(deletes[1]?.headers.get("Idempotency-Key")).toBe(
    deletes[0]?.headers.get("Idempotency-Key"),
  );
});

test("web_delete_access_loss_closes_dialog_and_says_stopped", async () => {
  const fake = household();
  fake.rules = [rule()];
  const { view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  await openDelete(view);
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
  expect(fake.sent.some(({ method }) => method === "DELETE")).toBe(false);
});

test("web_delete_denied_answer_closes_and_says_stopped", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 1 })];
  fake.before = ({ method, path }) =>
    method === "DELETE" && path === `/api/workflows/v1/rules/${ruleId}`
      ? problem(403, "urn:stube:problem:forbidden", "Forbidden")
      : undefined;
  const { view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  const dialog = await openDelete(view);
  await fireEvent.click(dialog.getByRole("button", { name: "Delete rule" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(
    await view.findByText(
      "You can no longer see the table or list of this rule.",
    ),
  ).toBeTruthy();
});

test("web_delete_focuses_next_rule_menu_else_new_rule", async () => {
  const fake = household();
  fake.rules = [
    rule(),
    rule(
      { id: `stube:workflows:rule:${secondRuleId}`, label: "Bread" },
      definition({ label: "Bread" }),
    ),
  ];
  const { view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  const milkDialog = await openDelete(view, "Milk");
  await fireEvent.click(
    milkDialog.getByRole("button", { name: "Delete rule" }),
  );
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(await view.findByText("Rule deleted.")).toBeTruthy();
  const bread = view.getByRole("button", {
    name: "More actions for Bread",
  });
  await waitFor(() => {
    expect(document.activeElement).toBe(bread);
  });
  expect(fake.rules).toHaveLength(1);
  const breadDialog = await openDelete(view, "Bread");
  await fireEvent.click(
    breadDialog.getByRole("button", { name: "Delete rule" }),
  );
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  await waitFor(() => {
    expect(document.activeElement).toBe(
      view.getByRole("button", { name: "New rule" }),
    );
  });
  expect(fake.rules).toHaveLength(0);
});

test("web_delete_late_answer_is_ignored", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 1 })];
  let held = false;
  let release!: () => void;
  fake.after = ({ method, path }) => {
    if (
      !held &&
      method === "DELETE" &&
      path === `/api/workflows/v1/rules/${ruleId}`
    ) {
      held = true;
      return new Promise<Response>((resolve) => {
        release = () => {
          resolve(new Response(null, { status: 204 }));
        };
      });
    }
    return undefined;
  };
  const { view, ctx } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  const dialog = await openDelete(view);
  await fireEvent.click(dialog.getByRole("button", { name: "Delete rule" }));
  await waitFor(() => {
    expect(held).toBe(true);
  });
  ctx.window.close();
  await waitFor(() => {
    expect(ctx.signal.aborted).toBe(true);
  });
  release();
  await new Promise((resolve) => setTimeout(resolve, 30));
  expect(view.queryByText("Rule deleted.")).toBeNull();
  expect(ctx.calls.navigate).toEqual([]);
});
