import "../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../web/packages/tokens/dist/typography.css";
import { createTestContext } from "@stube/sdk/testing";
import { cleanup, render, waitFor, within } from "@testing-library/svelte";
import axe from "axe-core";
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

const LIST = "/lists/stube:tasks:list:home";

/** A list longer than the window, opened at `query`. Nobody but `looks` may change it. */
async function open(
  query: string,
  { width = 360, looks = false }: { width?: number; looks?: boolean } = {},
) {
  await page.viewport(width, 740);
  document.body.style.margin = "0";
  document.body.style.height = "740px";
  const items = Array.from({ length: 40 }, (_, at) => ({
    id: `t${String(at)}`,
    label: `Task ${String(at)}`,
    checked: at === 39,
    revision: 1,
  }));
  const list = {
    id: "home",
    name: "House",
    legacy: null,
    revision: 1,
    ...(looks && { kind: "added", owner: "kim", can_change: false }),
  };
  const fetch = (path: string) =>
    Promise.resolve(
      Response.json({
        items: path.includes("/lists")
          ? path.includes("deleted")
            ? []
            : [list]
          : path.includes("/shopping?")
            ? items
            : [],
        next_cursor: null,
      }),
    );
  const ctx = createTestContext({
    route: LIST + query,
    session: { accountId: "sam" },
  });
  const { container } = render(Root, {
    ctx: { ...ctx, api: { ...ctx.api, fetch } },
  });
  container.style.height = "100%";
  const view = within(container);
  await view.findByText("Task 0");
  const marked = () => [
    ...container.querySelectorAll<HTMLElement>("li[aria-current]"),
  ];
  const names = () => marked().map((row) => row.querySelector("b")?.innerText);
  const address = () => ctx.route.path + "?" + ctx.route.query.toString();
  return { ctx, view, container, items, marked, names, address };
}

const inView = (row: Element | undefined) => {
  const at = row?.getBoundingClientRect();
  return !!at && at.top >= 0 && at.bottom <= window.innerHeight;
};

test.each([
  [320, 1, false],
  [320, 2, false],
  [1280, 1, false],
  [360, 1, true],
])(
  "a_task_is_shown_and_marked: %i px, %s times, read only %s",
  async (width, scale, looks) => {
    largeText(scale);
    const { marked, names, container } = await open("?task=t30", {
      width,
      looks,
    });

    await waitFor(() => {
      expect(names()).toEqual(["Task 30"]);
    });
    const [row] = marked();
    await waitFor(() => {
      expect(document.activeElement).toBe(row);
    });
    expect(inView(row)).toBe(true);
    if (row) await expect.element(row).toHaveAccessibleName("Task 30");
    const found = await axe.run(container);
    expect(found.violations.map((one) => one.id)).toEqual([]);
    expect(document.documentElement.scrollWidth).toBe(width);
  },
);

test.each(["key", "pointer"])(
  "the_mark_goes_with_the_next_%s",
  async (next) => {
    const { marked, names, address, view } = await open("?task=t30");
    await waitFor(() => {
      expect(names()).toEqual(["Task 30"]);
    });
    const before = marked()[0]?.getBoundingClientRect().top;
    const words = view.getByText("Task 30").getBoundingClientRect().left;

    if (next === "key") await userEvent.keyboard("{Tab}");
    else await userEvent.click(view.getByText("Task 29"));

    await waitFor(() => {
      expect(names()).toEqual([]);
    });
    expect(address()).toBe(LIST + "?");
    const row = view.getByText("Task 30").closest("li");
    expect(row?.getBoundingClientRect().top).toBe(before);
    expect(view.getByText("Task 30").getBoundingClientRect().left).toBe(words);
    // The keyboard goes on from the row.
    if (next === "key")
      expect(row?.contains(document.activeElement)).toBe(true);
  },
);

test.each(["", "?task=gone", "?task=t39", "?task=%22%5D"])(
  "a_list_opens_as_usual_without_a_task_to_show: %s",
  async (query) => {
    const { names, container, view } = await open(query);
    await new Promise((done) => setTimeout(done, 100));

    expect(names()).toEqual([]);
    expect(inView(view.getByText("Task 0"))).toBe(true);
    expect(container.contains(document.activeElement)).toBe(false);
    expect(view.queryByRole("alert")).toBeNull();
  },
);

test("an_open_list_shows_the_task_each_time_its_address_opens", async () => {
  const { ctx, items, names } = await open("");
  ctx.navigate(LIST + "?task=t20");
  await waitFor(() => {
    expect(names()).toEqual(["Task 20"]);
  });

  // One that somebody added since.
  items.push({ id: "new", label: "New", checked: false, revision: 1 });
  ctx.navigate(LIST + "?task=new");
  await waitFor(() => {
    expect(names()).toEqual(["New"]);
  });
  expect(document.activeElement?.textContent).toContain("New");

  (document.activeElement as HTMLElement).blur();
  ctx.navigate(LIST + "?task=new");
  await waitFor(() => {
    expect(document.activeElement?.textContent).toContain("New");
  });
});

test("a_task_being_changed_keeps_the_focus", async () => {
  const { ctx, view, names } = await open("");
  const more = await view.findByRole("button", { name: /Task 3$/ });
  await waitFor(() => {
    expect(more.hasAttribute("disabled")).toBe(false);
  });
  await userEvent.click(more);
  const field = await view.findByDisplayValue("Task 3");
  await userEvent.type(field, "x");

  ctx.navigate(LIST + "?task=t20");
  await new Promise((done) => setTimeout(done, 100));

  expect(document.activeElement).toBe(field);
  expect(names()).toEqual([]);
});
