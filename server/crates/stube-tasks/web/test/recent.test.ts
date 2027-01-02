import { createTestContext } from "@stube/sdk/testing";
import { cleanup, render, within } from "@testing-library/svelte";
import axe from "axe-core";
import { afterEach, expect, test } from "vitest";
import { page } from "vitest/browser";
import Root from "../src/Root.svelte";
import { press as press_ } from "./more.ts";

afterEach(async () => {
  cleanup();
  await page.viewport(360, 740);
});

const until = "2027-01-29T10:00:00Z";
const milk = { id: "d2", names: ["Milk"], count: 1, restorable_until: until };
const cleared = {
  id: "d1",
  names: ["Bread", "Eggs", "Rice"],
  count: 12,
  restorable_until: until,
};
const problem = (status: number, type = "not-found") =>
  Response.json(
    { type: "urn:stube:problem:" + type, title: "No", status },
    { status, headers: { "content-type": "application/problem+json" } },
  );

/** A server on which a phone deleted a task, and whose answers a test can replace. */
function open(kind = "private") {
  const ctx = createTestContext({ route: "/lists/mine" });
  const state = {
    lists: [
      {
        id: "mine",
        name: "Mine",
        kind,
        legacy: null,
        revision: 0,
        tasks: 0,
        seen_by: kind === "private" ? "you" : "household",
      },
    ],
    deletions: [milk, cleared],
    rows: [] as object[],
    read: undefined as (() => Response) | undefined,
    restore: undefined as (() => Response) | undefined,
    keys: [] as (string | null)[],
  };
  function fetch(path: string, init?: RequestInit) {
    const url = path.replace("/api/tasks/v1", "");
    const answer = (items: unknown) =>
      Response.json({ items, next_cursor: null });
    let reply = answer([]);
    if (url.startsWith("/lists/mine/deletions")) {
      const second = url.includes("cursor=next");
      reply =
        state.read?.() ??
        Response.json({
          items: state.deletions.slice(second ? 1 : 0, second ? undefined : 1),
          next_cursor: !second && state.deletions.length > 1 ? "next" : null,
        });
    } else if (url.endsWith("/restore")) {
      state.keys.push(new Headers(init?.headers).get("Idempotency-Key"));
      reply = state.restore?.() ?? Response.json({ restored: 1 });
      if (reply.ok) {
        state.deletions = state.deletions.filter(
          (row) => !url.includes(row.id),
        );
        state.rows = [
          { id: "milk", label: "Milk", checked: false, revision: 1 },
        ];
      }
    } else if (url.startsWith("/lists") && !url.includes("deleted=true"))
      reply = answer(state.lists);
    else if (url.startsWith("/shopping")) reply = answer(state.rows);
    return Promise.resolve(reply);
  }
  render(Root, { ctx: { ...ctx, api: { ...ctx.api, fetch } } });
  const view = within(document.body);
  const click = (name: string | RegExp) => press_(view, name);
  const show = async () => {
    await view.findByText("Your list is empty.");
    await click("Recently deleted");
    return within(await view.findByRole("dialog"));
  };
  return { view, state, click, show };
}

test("restores what a phone deleted", async () => {
  const { view, state, click, show } = open();
  const dialog = await show();
  await dialog.findByText("Can be restored until January 29, 2027");
  dialog.getByText("Bread, Eggs, Rice and 9 more, until January 29, 2027");
  dialog.getByRole("button", { name: "Restore 12 completed tasks" });
  dialog.getByText(/Only you see this/);
  expect((await axe.run(document.body)).violations.map((v) => v.id)).toEqual(
    [],
  );
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(360);
  const heading = view.getByRole("heading", { name: "Mine", hidden: true });
  expect(heading.getBoundingClientRect().height).toBeLessThan(40);
  await click("Restore Milk");
  await view.findByText("Restored “Milk”.");
  await view.findByRole("checkbox", { name: "Complete Milk" });
  expect(view.queryByRole("dialog")).toBeNull();
  expect(state.deletions).toEqual([cleared]);
});

test("says when it is too late", async () => {
  const { view, state, click, show } = open();
  const dialog = await show();
  state.restore = () => problem(404);
  await dialog.findByText("12 completed tasks");
  state.deletions = [cleared];
  await click("Restore Milk");
  const alert = await dialog.findByRole("alert");
  expect(alert.textContent).toBe("“Milk” cannot be restored any more.");
  expect(view.queryByRole("button", { name: "Restore Milk" })).toBeNull();
  dialog.getByRole("button", { name: "Restore 12 completed tasks" });
});

test("restores once when the answer was lost", async () => {
  const { view, state, click, show } = open("shared");
  const dialog = await show();
  dialog.getByText(/Everyone who can use this list sees this/);
  state.restore = () => problem(503, "unavailable");
  await click("Restore Milk");
  await dialog.findByText(/restored only once/);
  state.restore = undefined;
  await click("Restore Milk");
  await view.findByText("Restored “Milk”.");
  expect(state.keys.length).toBe(2);
  expect(state.keys[0]).toBe(state.keys[1]);
});

test("loads again after a failure, and says that nothing was deleted", async () => {
  const { state, click, show } = open();
  state.read = () => problem(500, "internal");
  const dialog = await show();
  await dialog.findByText("Could not load the deleted tasks.");
  state.read = undefined;
  state.deletions = [];
  await click("Try again");
  await dialog.findByText(
    "Nothing was deleted from this list in the last 30 days.",
  );
});

test("shows nothing of a list that the person lost", async () => {
  const { view, state, show } = open("shared");
  state.read = () => problem(404);
  await show();
  await view.findByText("That list was removed.");
  expect(view.queryByRole("dialog")).toBeNull();
  cleanup();
  const again = open("shared");
  again.state.read = () => problem(403, "forbidden");
  await again.show();
  await again.view.findByText("You no longer have access to this list.");
  expect(again.view.queryByRole("dialog")).toBeNull();
});
