import { createTestContext } from "@stube/sdk/testing";
import { cleanup, fireEvent, render, waitFor, within } from "@testing-library/svelte";
import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { iPhone, touchScreen } from "../../../../../web/packages/ui/test/iphone.ts";
import Root from "../src/Root.svelte";
import { lists } from "./fixtures.ts";

afterEach(async () => {
  cleanup();
  vi.restoreAllMocks();
  document.body.removeAttribute("style");
  window.scrollTo(0, 0);
  await page.viewport(360, 740);
});

const box = (element: Element) => element.getBoundingClientRect();

/** The task `name` of a long list, being edited with the keyboard open. */
async function editing(name: string, width: number, height: number) {
  await page.viewport(width, height);
  document.body.style.margin = "0";
  touchScreen();
  const items = Array.from({ length: 20 }, (_, n) => ({
    id: String(n),
    label: `Task ${String(n + 1)}`,
    checked: false,
    revision: 1,
  }));
  const ctx = createTestContext({ route: "/shopping" });
  const fetch = (path: string) =>
    Promise.resolve(
      path.endsWith("/lists")
        ? lists()
        : Response.json({
            items: path.includes("/shopping") ? items : [],
            next_cursor: null,
          }),
    );
  const { container } = render(Root, { ctx: { ...ctx, api: { ...ctx.api, fetch } } });
  const { keyboard } = await iPhone(container);
  const view = within(container);
  const edit = await view.findByRole("button", { name: `Edit ${name}` });
  await fireEvent.click(edit);
  const save = await view.findByRole("button", { name: "Save" });
  const form = save.closest("form");
  if (!form) throw new Error("no form");
  const field = within(form).getByLabelText("Name");
  field.focus();
  return { field, save, keyboard };
}

test.each([0, 180, 330])("a_keyboard_leaves_the_task_and_save_in_view: moved by %s", async (moved) => {
  const { field, save, keyboard } = await editing("Task 18", 390, 635);
  keyboard(384, moved);
  await waitFor(() => {
    expect(box(field).top).toBeGreaterThanOrEqual(0);
    expect(box(save).bottom).toBeLessThanOrEqual(384);
  });
});

test("the_task_is_in_view_on_a_phone_held_sideways", async () => {
  const { field, keyboard } = await editing("Task 18", 750, 219);
  keyboard(50, 119);
  await waitFor(() => {
    expect(box(field).top).toBeGreaterThanOrEqual(0);
    expect(box(field).bottom).toBeLessThanOrEqual(50);
  });
});
