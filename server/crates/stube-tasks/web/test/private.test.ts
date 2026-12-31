import { createTestContext } from "@stube/sdk/testing";
import { cleanup, fireEvent, render, within } from "@testing-library/svelte";
import axe from "axe-core";
import { afterEach, expect, test, beforeEach, vi } from "vitest";
import { page } from "vitest/browser";
import Root from "../src/Root.svelte";
import { offered, meta } from "./more.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date("2026-12-20T10:00:00"));
});
afterEach(() => {
  vi.useRealTimers();
});

afterEach(async () => {
  cleanup();
  await page.viewport(360, 740);
});

const alex = "stube:core:account:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";
const shopping = {
  id: "shopping",
  name: "Shopping",
  legacy: "shopping",
  revision: 1,
  kind: "shared",
};
const mine = {
  id: "mine",
  name: "Private",
  legacy: null,
  revision: 0,
  deletable: false,
  kind: "private",
  seen_by: "you",
};

function open(lists: object[], route = "/shopping") {
  const ctx = createTestContext({ session: { accountId: alex }, route });
  const weekly: object[] = [];
  const sent: unknown[] = [];
  function fetch(path: string, init?: RequestInit) {
    if (typeof init?.body === "string") {
      const body = JSON.parse(init.body) as object;
      sent.push(body);
      weekly.splice(0, 1, { id: "one", revision: 0, ...body });
      return Promise.resolve(Response.json(weekly[0]));
    }
    // A guest gets no names.
    if (path.endsWith("/members") && lists.length === 1)
      return Promise.resolve(new Response(null, { status: 403 }));
    const items = path.endsWith("/lists")
      ? lists
      : path.endsWith("/members")
        ? [{ id: alex, display_name: "Alex", username: "alex", role: "member" }]
        : path.includes("/chores?list_id=mine")
          ? weekly
          : [];
    return Promise.resolve(Response.json({ items, next_cursor: null }));
  }
  const { container } = render(Root, {
    ctx: { ...ctx, api: { ...ctx.api, fetch } },
  });
  return { view: within(container), container, sent };
}

test("groups lists by who sees them", async () => {
  await page.viewport(900, 740);
  const { view, container } = open([shopping, mine]);
  const only = await view.findByRole("heading", { name: "Only you" });
  const together = view.getByRole("heading", {
    name: "Shared with the household",
  });
  const own = view.getByRole("button", { name: "Private" });
  const ours = view.getByRole("button", { name: "Shopping" });
  const order = [only, own, together, ours];
  for (const [i, next] of order.slice(1).entries())
    expect(order[i]?.compareDocumentPosition(next)).toBe(
      Node.DOCUMENT_POSITION_FOLLOWING,
    );
  // The app still opens what the household shares.
  expect(ours.getAttribute("aria-current")).toBe("page");
  expect((await axe.run(container)).violations.map((v) => v.id)).toEqual([]);
  // The narrow screen has one picker instead of the two groups.
  await page.viewport(360, 740);
  await fireEvent.click(view.getByRole("combobox", { name: "Lists" }));
  expect(view.getAllByRole("option").map((o) => o.textContent.trim())).toEqual([
    "Private · Only you",
    "Shopping",
  ]);
  expect((await axe.run(container)).violations.map((v) => v.id)).toEqual([]);
});

test("says who sees a new task", async () => {
  await page.viewport(900, 740);
  const { view, container } = open([shopping, mine]);
  // Nothing says who sees the list before it is known.
  expect(view.queryByText(/except guests/)).toBeNull();
  await view.findByText(/Everyone in this household except guests/);
  await fireEvent.click(await view.findByRole("button", { name: "Private" }));
  await view.findByText("Only you can see and edit the tasks in this list.");
  expect(view.queryByText(/except guests/)).toBeNull();
  expect(await offered(view)).not.toContain("Edit list");
  // The form for a new list asks who sees it, whatever list is open.
  await view.findByText("Your list is empty.");
  await fireEvent.click(view.getByRole("button", { name: "New list" }));
  view.getByRole("radiogroup", { name: "Who sees it" });
  expect(view.queryByText(/^Only you can see and edit/)).toBeNull();
  expect((await axe.run(container)).violations.map((v) => v.id)).toEqual([]);
});

test("leaves out the person for a weekly task in Private", async () => {
  const { view, container, sent } = open([shopping, mine], "/lists/mine");
  await view.findByText("Your list is empty.");
  await fireEvent.input(view.getByLabelText("Task"), {
    target: { value: "Practice" },
  });
  await fireEvent.click(view.getByLabelText("Repeat weekly"));
  expect(view.queryByRole("combobox", { name: "Assigned to" })).toBeNull();
  await fireEvent.input(view.getByLabelText("Due date"), {
    target: { value: "2026-12-29" },
  });
  expect((await axe.run(container)).violations.map((v) => v.id)).toEqual([]);
  await fireEvent.click(view.getByText("Add"));
  await view.findByText(meta("Weekly · Dec 29"));
  await fireEvent.click(view.getByRole("button", { name: "Edit Practice" }));
  expect(view.queryByRole("combobox", { name: "Assigned to" })).toBeNull();
  await fireEvent.input(view.getByLabelText("Name"), {
    target: { value: "Piano" },
  });
  await fireEvent.click(view.getByRole("button", { name: "Save" }));
  await view.findByText("Piano");
  const day = { due_on: "2026-12-29", assignee: alex };
  expect(sent).toEqual([
    { title: "Practice", list_id: "mine", ...day },
    { title: "Piano", revision: 0, ...day },
  ]);
});

test("a guest finds only their own list", async () => {
  const { view } = open([mine]);
  await view.findByText("Only you can see and edit the tasks in this list.");
  await view.findByText("Your list is empty.");
  expect(view.queryByRole("heading", { name: /household/ })).toBeNull();
  expect(view.queryByRole("button", { name: "New list" })).toBeNull();
});
