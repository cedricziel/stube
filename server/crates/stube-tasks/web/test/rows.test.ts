import "../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../web/packages/tokens/dist/typography.css";
import { createTestContext } from "@stube/sdk/testing";
import { cleanup, render, waitFor, within } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import { largeText } from "../../../../../web/packages/ui/test/large-text.ts";
import Root from "../src/Root.svelte";

afterEach(async () => {
  cleanup();
  document.documentElement.removeAttribute("style");
  document.body.removeAttribute("style");
  await page.viewport(360, 740);
});

const LONG = "Clean the gutters and take the leaves away";

/** A list with two weekly tasks and a simple one; `answer` is what completing says. */
async function open(
  width: number,
  answer: () => Response | Promise<Response> = () => Response.json({}),
) {
  await page.viewport(width, 740);
  document.body.style.margin = "0";
  const sent: string[] = [];
  const chores = [
    { id: "bins", title: "Bins", due_on: "2031-03-04", assignee: "sam" },
    { id: "gutter", title: LONG, due_on: "2031-03-05", assignee: null },
  ].map((row) => ({ ...row, revision: 1 }));
  const items = [{ id: "milk", label: "Milk", checked: false, revision: 1 }];
  const fetch = async (path: string, init?: RequestInit) => {
    if (init?.method && init.method !== "GET") {
      sent.push(`${init.method} ${path} ${init.body as string}`);
      const said = await answer();
      if (said.ok && path.includes("/chores/bins") && chores[0])
        chores[0].due_on = "2031-03-11";
      if (said.ok && path.includes("/shopping/milk") && items[0])
        items[0].checked = !items[0].checked;
      return said;
    }
    return Response.json({
      items: path.endsWith("/members")
        ? [{ id: "sam", display_name: "Sam", username: "sam", role: "member" }]
        : path.includes("/lists")
          ? path.includes("deleted")
            ? []
            : [{ id: "c", name: "Chores", legacy: "chores", revision: 1 }]
          : path.includes("/chores?")
            ? chores
            : items,
      next_cursor: null,
    });
  };
  const ctx = createTestContext({
    route: "/chores",
    session: { accountId: "sam" },
  });
  const { container } = render(Root, {
    ctx: { ...ctx, api: { ...ctx.api, fetch } },
  });
  const view = within(container);
  const box = async (name: string) => {
    const found = await view.findByRole<HTMLInputElement>("checkbox", { name });
    await waitFor(() => {
      expect(found.disabled).toBe(false);
    });
    return found;
  };
  await box("Complete Bins");
  return { view, container, box, sent };
}

const area = (element: Element) => element.getBoundingClientRect();

test.each([
  [320, 1],
  [320, 2],
  [1280, 1],
])(
  "box_title_and_menu_share_a_row_with_who_and_when_below: %i px, %s times",
  async (width, scale) => {
    largeText(scale);
    const { view, container, box } = await open(width);
    for (const [name, label] of [
      ["Bins", "Complete Bins"],
      [LONG, `Complete and take over ${LONG}`],
    ] as const) {
      const row = area((await box(label)).closest("li") as Element);
      const tick = area(await box(label));
      const title = area(view.getByText(name));
      const more = area(view.getByRole("button", { name: `Edit ${name}` }));
      const when = area(
        view.getByText(name === "Bins" ? /Weekly · Sam/ : /Weekly · Unass/),
      );
      expect(tick.right).toBeLessThan(title.left);
      expect(title.right).toBeLessThanOrEqual(more.left);
      expect(more.right).toBeLessThanOrEqual(row.right + 0.5);
      for (const part of [tick, more]) {
        expect(part.top).toBeGreaterThanOrEqual(row.top);
        expect(part.bottom).toBeLessThanOrEqual(row.bottom);
      }
      expect(Math.abs(when.left - title.left)).toBeLessThan(1);
      expect(when.top - title.bottom).toBeLessThan(8 * scale);
      expect(when.top).toBeGreaterThanOrEqual(title.bottom - 1);
      expect(row.height).toBeGreaterThanOrEqual(44);
    }
    expect(container.scrollWidth).toBeLessThanOrEqual(width);
  },
);

test("ticking_a_weekly_task_moves_it_on_and_clears_the_box", async () => {
  let reply!: (response: Response) => void;
  const { view, box, sent } = await open(
    320,
    () => new Promise((resolve) => (reply = resolve)),
  );
  const bins = await box("Complete Bins");
  await userEvent.click(bins);
  expect(bins.checked).toBe(true);
  expect(sent).toEqual([
    'POST /api/tasks/v1/chores/bins/complete {"due_on":"2031-03-04","take_over":false}',
  ]);
  reply(Response.json({}));
  await view.findByText(/Mar 11/);
  await waitFor(() => {
    expect(bins.checked).toBe(false);
  });
  expect(bins.isConnected).toBe(true);
});

test("a_refused_tick_is_taken_back", async () => {
  const { view, box } = await open(320, () =>
    Response.json({ errors: [] }, { status: 422 }),
  );
  await userEvent.click(await box("Complete Milk"));
  await view.findByText("“Milk”: Check the details and try again.");
  expect((await box("Complete Milk")).checked).toBe(false);
});

test("an_unconfirmed_tick_is_not_shown_as_done", async () => {
  const { view, box } = await open(320, () =>
    Promise.reject(new Error("lost")),
  );
  const bins = await box("Complete Bins");
  await userEvent.click(bins);
  await view.findByText("Retry");
  expect(bins.checked).toBe(false);
});

test("a_finished_task_can_be_opened_again_by_its_box", async () => {
  const { view, box, sent } = await open(320);
  await userEvent.click(await box("Complete Milk"));
  await view.findByText("Completed (1)");
  const milk = await box("Complete Milk");
  expect(milk.checked).toBe(true);
  await userEvent.click(milk);
  await waitFor(() => {
    expect(view.queryByText("Completed (1)")).toBeNull();
  });
  expect((await box("Complete Milk")).checked).toBe(false);
  expect(sent.at(-1)).toContain('"checked":false');
});

test("says_that_whoever_completes_an_open_task_takes_it_over", async () => {
  const { box } = await open(320);
  await expect
    .element(await box(`Complete and take over ${LONG}`))
    .toHaveAccessibleDescription("Whoever completes it takes it over.");
});

test("a_new_task_is_one_line_until_somebody_is_at_it", async () => {
  const { view, container } = await open(320);
  const field = view.getByLabelText("Task");
  const add = view.getByRole("button", { name: "Add" });
  const weekly = () => view.queryByLabelText("Repeat weekly");
  const choice = () => view.getByLabelText("Repeat weekly");
  expect(weekly()).toBeNull();
  expect(container.querySelector("[data-new]")?.clientHeight).toBeLessThan(60);
  expect(Math.abs(area(field).bottom - area(add).bottom)).toBeLessThan(1);

  await userEvent.click(field);
  await view.findByLabelText("Repeat weekly");
  // Still there for the click that is meant for it, in an empty field too.
  await userEvent.click(choice());
  await view.findByLabelText("Due date");
  await userEvent.click(choice());
  expect(weekly()).not.toBeNull();

  await userEvent.click(view.getByRole("heading", { name: "Chores" }));
  await waitFor(() => {
    expect(weekly()).toBeNull();
  });
  await userEvent.fill(field, "Milk");
  await userEvent.click(view.getByRole("heading", { name: "Chores" }));
  expect(weekly()).not.toBeNull();
});

test("the_row_under_the_pointer_gets_the_click_although_the_choices_close", async () => {
  const { view, box, sent } = await open(320);
  await userEvent.click(view.getByLabelText("Task"));
  await view.findByLabelText("Repeat weekly");
  await userEvent.click(await box("Complete Bins"));
  expect(sent[0]).toContain("/chores/bins/complete");
  await waitFor(() => {
    expect(view.queryByLabelText("Repeat weekly")).toBeNull();
  });
});

test("the_keyboard_reaches_the_choices_and_leaves_them", async () => {
  const { view } = await open(1280);
  view.getByLabelText("Task").focus();
  const weekly = await view.findByLabelText("Repeat weekly");
  await userEvent.keyboard("{Tab}");
  expect(document.activeElement).toBe(weekly);
  await userEvent.keyboard("{Tab}");
  await waitFor(() => {
    expect(view.queryByLabelText("Repeat weekly")).toBeNull();
  });
});
