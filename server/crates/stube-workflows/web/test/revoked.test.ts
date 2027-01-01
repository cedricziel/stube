import { fireEvent, waitFor } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import { garage, milk, oil, pantry, shopping, tableId } from "./fake.ts";
import { closeAll, fillRule, household, open, pickRow } from "./household.ts";

afterEach(closeAll);

test("web_revoked_picker_clears", async () => {
  const fake = household();
  const { container, view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await fillRule(view);
  expect(view.getByRole("button", { name: "Turn on rule" })).toBeTruthy();

  fake.tables = [];
  fake.resync();
  expect(
    await view.findByText("You can no longer see this table. Choose again."),
  ).toBeTruthy();
  expect(view.queryByRole("radio", { name: "Pantry" })).toBeNull();
  expect(view.queryByRole("combobox", { name: "Row" })).toBeNull();
  expect(view.getByLabelText<HTMLInputElement>("Item").value).toBe("");
  expect(
    view.getByRole("button", { name: "Turn on rule" }).hasAttribute("disabled"),
  ).toBe(true);
  expect(container.textContent).not.toContain("Milk");

  fake.tables = [pantry];
  fake.rows.set(tableId, [milk]);
  fake.resync();
  await view.findByRole("radio", { name: "Pantry" });
  await fillRule(view);
  fake.rows.set(tableId, []);
  document.dispatchEvent(new Event("visibilitychange"));
  expect(
    await view.findByText("You can no longer see this row. Choose again."),
  ).toBeTruthy();
  expect(
    view.getByRole<HTMLInputElement>("radio", { name: "Pantry" }).checked,
  ).toBe(true);
  expect(view.queryByRole("combobox", { name: "Row" })).toBeNull();
  expect(view.getByLabelText<HTMLInputElement>("Item").value).toBe("");
  expect(
    view.getByRole("button", { name: "Turn on rule" }).hasAttribute("disabled"),
  ).toBe(true);

  fake.rows.set(tableId, [milk]);
  fake.resync();
  await view.findByRole("combobox", { name: "Row" });
  await pickRow(view);
  fake.lists = [];
  fake.focusAgain();
  expect(
    await view.findByText(
      "You can no longer see this shopping list. Choose again.",
    ),
  ).toBeTruthy();
  expect(view.queryByRole("radio", { name: "Shopping" })).toBeNull();
  expect(
    view.getByRole("button", { name: "Turn on rule" }).hasAttribute("disabled"),
  ).toBe(true);

  fake.tables = [pantry, garage];
  fake.rows.set(garage.id, [oil]);
  fake.lists = [shopping];
  fake.resync();
  await view.findByRole("radio", { name: "Shopping" });
  await fireEvent.click(view.getByRole("radio", { name: "Shopping" }));
  await view.findByRole("combobox", { name: "Row" });

  let held = false;
  let release!: () => void;
  fake.after = async ({ method, path }) => {
    if (
      !held &&
      method === "GET" &&
      path === `/api/tables/v1/tables/${tableId}/rows`
    ) {
      held = true;
      return new Promise<Response>((resolve) => {
        release = () => {
          resolve(new Response(null, { status: 404 }));
        };
      });
    }
    return undefined;
  };
  fake.resync();
  await waitFor(() => {
    expect(held).toBe(true);
  });
  await fireEvent.click(await view.findByRole("radio", { name: "Garage" }));
  await view.findByRole("combobox", { name: "Row" });
  release();
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(
    view.getByRole<HTMLInputElement>("radio", { name: "Garage" }).checked,
  ).toBe(true);
  await pickRow(view, "Oil");
  expect(view.getByRole("combobox", { name: "Row" }).textContent).toContain(
    "Oil",
  );
  await fireEvent.click(await view.findByRole("combobox", { name: "Row" }));
  expect(view.queryByRole("option", { name: "Milk" })).toBeNull();
  expect(view.getByRole("option", { name: "Oil" })).toBeTruthy();
});

test("web_late_answer_after_session_end_is_ignored", async () => {
  const fake = household();
  const { container, ctx, view } = await open(fake, "/new");
  await view.findByRole("heading", { name: "Set up a rule" });
  await fillRule(view);
  let held = false;
  let release!: () => void;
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
  fake.resync();
  await waitFor(() => {
    expect(held).toBe(true);
  });
  ctx.window.close();
  await waitFor(() => {
    expect(ctx.signal.aborted).toBe(true);
  });
  release();
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(container.textContent).not.toContain("Pantry");
  expect(container.textContent).not.toContain("Milk");
  expect(container.textContent).not.toContain("Shopping");
});
