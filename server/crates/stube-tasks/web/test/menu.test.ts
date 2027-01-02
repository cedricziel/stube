import "../../../../../web/packages/tokens/dist/tokens.css";
import { createTestContext } from "@stube/sdk/testing";
import { cleanup, render, waitFor } from "@testing-library/svelte";
import axe from "axe-core";
import { afterEach, beforeEach, expect, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import { pressAndHold } from "../../../../../web/packages/ui/test/browser/touch.ts";
import Root from "../src/Root.svelte";

beforeEach(async () => {
  await page.viewport(900, 740);
});
afterEach(async () => {
  cleanup();
  await page.viewport(360, 740);
});

async function start(more: object[] = []) {
  const items = [{ id: "milk", label: "Milk", checked: false, revision: 1 }];
  const chores = [
    {
      id: "bins",
      title: "Bins",
      due_on: "2027-01-05",
      assignee: null,
      revision: 1,
    },
  ];
  const lists = [
    {
      id: "s",
      name: "Shopping",
      legacy: "shopping",
      revision: 1,
      deletable: false,
    },
    { id: "trip", name: "Trip", legacy: null, revision: 1, deletable: true },
    ...more,
  ];
  const writes: string[] = [];
  const ctx = createTestContext({
    route: "/shopping",
    module: { id: "tasks", version: "0" },
  });
  const fetch = (url: string, init?: RequestInit) => {
    const path = url.replace("/api/tasks/v1", "");
    if (init?.method && init.method !== "GET") {
      writes.push(init.method + " " + path);
      const id = /\/(\w+)(\?|\/|$)/.exec(path.slice(1))?.[1];
      for (const rows of [items, lists] as { id: string }[][]) {
        const at = rows.findIndex((row) => row.id === id);
        if (init.method === "DELETE" && at >= 0) rows.splice(at, 1);
      }
      return Promise.resolve(Response.json({ deletion_id: "d" }));
    }
    const rows = path.endsWith("/lists")
      ? lists
      : path.endsWith("/members")
        ? [{ id: "sam", display_name: "Sam", username: "sam", role: "member" }]
        : !path.includes("list_id=s&")
          ? []
          : path.startsWith("/chores")
            ? chores
            : items;
    return Promise.resolve(Response.json({ items: rows, next_cursor: null }));
  };
  const view = render(Root, { ctx: { ...ctx, api: { ...ctx.api, fetch } } });
  await waitFor(() => {
    expect(
      view.getByRole("button", { name: "Edit Milk" }).hasAttribute("disabled"),
    ).toBe(false);
  });
  return { ctx, writes, view };
}
const menu = () =>
  document.querySelector<HTMLElement>("[role=menu]:popover-open");
const named = () => menu()?.getAttribute("aria-label");
const items = () => [
  ...(menu()?.querySelectorAll<HTMLButtonElement>("[role=menuitem]") ?? []),
];
const offered = () =>
  items().map((item) => item.textContent.replace(/\s+/g, " ").trim());
async function choose(name: string) {
  const found = items().find((item) => item.textContent.trim() === name);
  if (!found) throw new Error(`${name} is not offered`);
  await userEvent.click(found);
}
const rightClick = (element: Element) =>
  userEvent.click(element, { button: "right" });

test("a right click on a task opens its actions", async () => {
  const { view, writes } = await start();
  await rightClick(view.getByText("Milk"));
  expect(named()).toBe("Actions for Milk");
  expect(offered()).toEqual(["Complete", "Edit", "Move to Trip", "Delete"]);
  expect((await axe.run(view.container)).violations).toEqual([]);
  await choose("Complete");
  await waitFor(() => {
    expect(writes).toEqual(["PUT /shopping/milk/checked"]);
  });
});

test("the menu names an action as the row does", async () => {
  const { view } = await start();
  expect(
    view.getByRole("checkbox", { name: "Complete and take over Bins" }),
  ).toBeTruthy();
  await rightClick(view.getByText("Bins"));
  expect(offered()[0]).toBe("Complete and take over");
});

test("the menu key opens the actions and Escape goes back", async () => {
  const { view } = await start();
  const edit = view.getByRole("button", { name: "Edit Milk" });
  edit.focus();
  await userEvent.keyboard("{Shift>}{F10}{/Shift}");
  expect(named()).toBe("Actions for Milk");
  await userEvent.keyboard("{Escape}");
  expect(menu()).toBeNull();
  expect(document.activeElement).toBe(edit);
});

test("press and hold opens the actions", async () => {
  const { view } = await start();
  await pressAndHold(view.getByText("Milk"));
  expect(offered()).toEqual(["Complete", "Edit", "Move to Trip", "Delete"]);
});

test("deletes a task from its menu and offers undo", async () => {
  const { view, writes } = await start();
  await rightClick(view.getByText("Milk"));
  await choose("Delete");
  await view.findByText("Deleted “Milk”.");
  expect(writes).toEqual(["DELETE /shopping/milk?revision=1"]);
  await waitFor(() => {
    expect(document.activeElement?.textContent.trim()).toBe("Undo delete");
  });
});

test("moves a task to another list from its menu", async () => {
  const { view, writes } = await start();
  await rightClick(view.getByText("Milk"));
  await choose("Move to Trip");
  await view.findByText("Moved “Milk” to Trip.");
  expect(writes).toEqual(["POST /shopping/milk/move"]);
});

test("with many other lists, one line opens the choice of a list", async () => {
  const names = ["Garden", "Party", "Pharmacy", "School", "Work"];
  const { view, writes } = await start(
    names.map((name) => ({
      id: name.toLowerCase(),
      name,
      legacy: null,
      revision: 1,
      deletable: true,
    })),
  );
  await rightClick(view.getByText("Milk"));
  expect(offered()).toEqual(["Complete", "Edit", "Move to …", "Delete"]);
  await choose("Move to …");
  expect(named()).toBe("Move Milk to");
  expect(offered()).toEqual(["Trip", ...names]);
  expect(document.activeElement?.textContent.trim()).toBe("Trip");
  expect((await axe.run(view.container)).violations).toEqual([]);
  await choose("Party");
  await view.findByText("Moved “Milk” to Party.");
  expect(writes).toEqual(["POST /shopping/milk/move"]);
});

test("Escape in the choice of a list moves nothing", async () => {
  const names = ["Garden", "Party", "Pharmacy", "School", "Work"];
  const { view, writes } = await start(
    names.map((name) => ({
      id: name,
      name,
      legacy: null,
      revision: 1,
      deletable: true,
    })),
  );
  const edit = view.getByRole("button", { name: "Edit Milk" });
  edit.focus();
  await userEvent.keyboard("{Shift>}{F10}{/Shift}");
  await choose("Move to …");
  await userEvent.keyboard("{Escape}");
  expect(menu()).toBeNull();
  expect(document.activeElement).toBe(edit);
  // The next menu starts with the actions again.
  await userEvent.keyboard("{Shift>}{F10}{/Shift}");
  expect(offered()).toEqual(["Complete", "Edit", "Move to …", "Delete"]);
  expect(writes).toEqual([]);
});

test("the row that is being edited keeps the menu of the system", async () => {
  const { view } = await start();
  await rightClick(view.getByText("Milk"));
  await choose("Edit");
  const field = await view.findByLabelText("Name");
  expect(document.activeElement).toBe(field);
  await rightClick(field);
  expect(menu()).toBeNull();
});

test("edits and deletes another list than the open one", async () => {
  const { ctx, view, writes } = await start();
  const trip = () => view.getByRole("button", { name: "Trip" });
  await rightClick(view.getByRole("button", { name: "Shopping" }));
  expect(offered()).toEqual(["Edit list"]);
  await userEvent.keyboard("{Escape}");
  await rightClick(trip());
  expect(offered()).toEqual(["Open Enter", "Edit list", "Delete list"]);
  await choose("Edit list");
  await waitFor(() => {
    expect(view.getByLabelText("List name")).toHaveProperty("value", "Trip");
  });
  expect(ctx.route.path).toBe("/lists/stube:tasks:list:trip");
  await userEvent.click(view.getByRole("button", { name: "Cancel" }));
  await rightClick(trip());
  await choose("Delete list");
  await view.findByText("Deleted the list “Trip”.");
  expect(writes).toEqual(["DELETE /lists/trip?revision=1"]);
});

test("the private list only offers to open it", async () => {
  const { ctx, view } = await start([
    {
      id: "own",
      name: "Private",
      legacy: null,
      revision: 0,
      deletable: false,
      kind: "private",
      seen_by: "you",
    },
  ]);
  const own = () => view.getByRole("button", { name: "Private" });
  await rightClick(own());
  expect(offered()).toEqual(["Open Enter"]);
  await userEvent.keyboard("{ArrowDown}{Enter}");
  await waitFor(() => {
    expect(ctx.route.path).toBe("/lists/stube:tasks:list:own");
  });
  await view.findByText("Only you can see and edit the tasks in this list.");
  await rightClick(own());
  expect(menu()).toBeNull();
  await rightClick(view.getByRole("heading", { name: "Private" }));
  expect(menu()).toBeNull();
});
