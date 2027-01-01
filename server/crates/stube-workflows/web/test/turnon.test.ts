import { fireEvent, waitFor, within } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import {
  definition,
  milk,
  nameField,
  rule,
  ruleId,
  shopping,
  tableId,
} from "./fake.ts";
import { closeAll, household, open } from "./household.ts";

afterEach(closeAll);

test("web_turn_on_dialog_stale_revision_reloads_list", async () => {
  const fake = household();
  fake.rules = [rule({ revision: 1, enabled: false })];
  const { view } = await open(fake, "/");
  await view.findByRole("heading", { name: "Workflows" });
  await fireEvent.click(await view.findByRole("button", { name: "Turn on" }));
  await view.findByRole("dialog", { name: "Turn on rule" });
  const before = fake.sent.filter(
    ({ method, path }) =>
      method === "GET" && path === "/api/workflows/v1/rules",
  ).length;
  fake.rules = [rule({ revision: 2, enabled: true })];
  await fireEvent.click(
    within(view.getByRole("dialog")).getByRole("button", {
      name: "Turn on rule",
    }),
  );
  expect(
    await view.findByText(
      "The rule changed meanwhile. Its new state is shown.",
    ),
  ).toBeTruthy();
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  await waitFor(() => {
    expect(view.getByRole("listitem").textContent).toContain("On");
  });
  expect(
    fake.sent.filter(
      ({ method, path }) =>
        method === "GET" && path === "/api/workflows/v1/rules",
    ).length,
  ).toBeGreaterThan(before);
});

test("web_turn_on_dialog_closes_when_access_ends", async () => {
  const cases = [
    ["rule", "resync"],
    ["table", "focus"],
    ["row", "visibility"],
    ["list", "resync"],
  ] as const;
  for (const [gone, trigger] of cases) {
    const fake = household();
    fake.rows.set(tableId, [
      {
        ...milk,
        cells: {
          ...milk.cells,
          [nameField]: { kind: "text", value: "Secret milk" },
        },
      },
    ]);
    fake.rules = [rule()];
    const { container, view } = await open(fake, "/");
    await fireEvent.click(await view.findByRole("button", { name: "Turn on" }));
    const dialog = within(
      await view.findByRole("dialog", { name: "Turn on rule" }),
    );
    await dialog.findByText(
      "When Stock of Secret milk falls below Minimum (now 5, minimum 2)",
    );
    if (gone === "rule") fake.rules = [];
    if (gone === "table") fake.tables = [];
    if (gone === "row") fake.rows.set(tableId, []);
    if (gone === "list") fake.lists = [];
    if (trigger === "resync") fake.resync();
    if (trigger === "focus") fake.focusAgain();
    if (trigger === "visibility")
      document.dispatchEvent(new Event("visibilitychange"));
    await waitFor(() => {
      expect(view.queryByRole("dialog")).toBeNull();
    });
    expect(
      await view.findByText(
        "You can no longer see the table or list of this rule.",
      ),
    ).toBeTruthy();
    expect(container.textContent).not.toContain("Secret milk");
    await closeAll();
  }
});

test("web_turn_on_dialog_lost_answer_repeats_same_key", async () => {
  const fake = household();
  fake.rules = [rule()];
  let dropped = false;
  fake.after = ({ method, path }) => {
    if (!dropped && method === "POST" && path.endsWith("/enable")) {
      dropped = true;
      return "drop";
    }
    return undefined;
  };
  const { view } = await open(fake, "/");
  await fireEvent.click(await view.findByRole("button", { name: "Turn on" }));
  const dialog = within(
    await view.findByRole("dialog", { name: "Turn on rule" }),
  );
  await fireEvent.click(dialog.getByRole("button", { name: "Turn on rule" }));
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
  await waitFor(() => {
    expect(view.getByRole("listitem").textContent).toContain("On");
  });
  const enables = fake.sent.filter(
    ({ method, path }) =>
      method === "POST" && path === `/api/workflows/v1/rules/${ruleId}/enable`,
  );
  expect(enables).toHaveLength(2);
  expect(enables[1]?.headers.get("Idempotency-Key")).toBe(
    enables[0]?.headers.get("Idempotency-Key"),
  );
  expect(enables[1]?.body).toEqual(enables[0]?.body);
  expect(enables[0]?.body).toEqual(definition());
  expect(enables[0]?.headers.get("If-Match")).toBe('"1"');
});

test("web_turn_on_dialog_closes_on_escape_while_outcome_unknown", async () => {
  const fake = household();
  fake.rules = [rule()];
  let dropped = false;
  fake.after = ({ method, path }) => {
    if (!dropped && method === "POST" && path.endsWith("/enable")) {
      dropped = true;
      return "drop";
    }
    return undefined;
  };
  const { view } = await open(fake, "/");
  await fireEvent.click(await view.findByRole("button", { name: "Turn on" }));
  const dialog = within(
    await view.findByRole("dialog", { name: "Turn on rule" }),
  );
  await fireEvent.click(dialog.getByRole("button", { name: "Turn on rule" }));
  await dialog.findByText(
    "Could not confirm. Try again: it happens only once.",
  );
  await userEvent.keyboard("{Escape}");
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  await waitFor(() => {
    expect(view.getByRole("listitem").textContent).toContain("On");
  });
});

test("web_only_some_people_audience_words", async () => {
  const fake = household();
  fake.lists = [{ ...shopping, seen_by: "people" }];
  fake.rules = [rule()];
  const { view } = await open(fake, "/");
  await fireEvent.click(await view.findByRole("button", { name: "Turn on" }));
  const dialog = within(
    await view.findByRole("dialog", { name: "Turn on rule" }),
  );
  expect(
    dialog.getByText("Only some people in the household can see this list."),
  ).toBeTruthy();
});
