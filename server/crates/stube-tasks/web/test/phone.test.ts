import { createTestContext } from "@stube/sdk/testing";
import {
  cleanup,
  fireEvent,
  render,
  waitFor,
  within,
} from "@testing-library/svelte";
import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import {
  arrow,
  iPhone,
  touchScreen,
} from "../../../../../web/packages/ui/test/iphone.ts";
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
async function editing(
  name: string,
  width: number,
  height: number,
  list = "shopping",
) {
  await page.viewport(width, height);
  document.body.style.margin = "0";
  touchScreen();
  const items = Array.from({ length: 20 }, (_, n) => ({
    id: String(n),
    label: `Task ${String(n + 1)}`,
    ...(list === "chores" && {
      title: `Task ${String(n + 1)}`,
      due_on: "2027-03-20",
    }),
    checked: false,
    revision: 1,
  }));
  const ctx = createTestContext({ route: `/${list}` });
  const fetch = (path: string) =>
    Promise.resolve(
      path.endsWith("/lists")
        ? lists()
        : Response.json({
            items: path.includes(`/${list}`) ? items : [],
            next_cursor: null,
          }),
    );
  const { container } = render(Root, {
    ctx: { ...ctx, api: { ...ctx.api, fetch } },
  });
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

test.each([0, 180, 330])(
  "a_keyboard_leaves_the_task_and_save_in_view: moved by %s",
  async (moved) => {
    const { field, save, keyboard } = await editing("Task 18", 390, 635);
    keyboard(384, moved);
    await waitFor(() => {
      expect(box(field).top).toBeGreaterThanOrEqual(0);
      expect(box(save).bottom).toBeLessThanOrEqual(384);
    });
  },
);

test("the_task_is_in_view_on_a_phone_held_sideways", async () => {
  const { field, keyboard } = await editing("Task 18", 750, 219);
  keyboard(50, 119);
  await waitFor(() => {
    expect(box(field).top).toBeGreaterThanOrEqual(0);
    expect(box(field).bottom).toBeLessThanOrEqual(50);
  });
});

test.each([
  ["both panes", 750, 219, 50, 119],
  ["one pane", 500, 146, 33, 107],
])(
  "safaris_arrow_goes_from_the_name_to_the_date: %s",
  async (_, width, height, left, moved) => {
    const { field, keyboard } = await editing(
      "Task 18",
      width,
      height,
      "chores",
    );
    keyboard(left, moved);
    const date = field.closest("form")?.querySelector("[type=date]");
    expect(date).toBeTruthy();
    await waitFor(() => {
      expect(box(field).top).toBeLessThan(left);
      expect(arrow(field)).toBe(date);
    });
  },
);

test.each([
  ["upright", 390, 635, 384, 0],
  ["upright at 150 percent", 268, 397, 256, 0],
  ["sideways", 750, 219, 50, 119],
  ["sideways at 150 percent", 500, 146, 36, 107],
])(
  "save_of_the_last_task_can_be_scrolled_above_the_keyboard: %s",
  async (_, width, height, left, moved) => {
    const { save, keyboard } = await editing(
      "Task 20",
      width,
      height,
      "chores",
    );
    keyboard(left, moved);
    await new Promise((resolve) => setTimeout(resolve, 100));
    // As far as a finger can scroll.
    const area = save.closest("section");
    for (
      let at = save.parentElement;
      at && area?.contains(at);
      at = at.parentElement
    )
      at.scrollTop = at.scrollHeight;
    expect(box(save).bottom).toBeLessThanOrEqual(left);
    expect(box(save).bottom).toBeGreaterThan(0);
  },
);
