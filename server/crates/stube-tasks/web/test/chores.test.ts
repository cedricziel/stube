import { lists } from "./fixtures.ts";
import { createTestContext } from "@stube/sdk/testing";
import {
  render,
  fireEvent,
  within,
  cleanup,
  waitFor,
} from "@testing-library/svelte";
import { afterEach, test, expect } from "vitest";
import Root from "../src/Root.svelte";

afterEach(cleanup);
const sam = "stube:core:account:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";
const bins = { title: "Bins", due_on: "2026-12-29", assignee: sam };
function household() {
  let items: (typeof bins & { id: string })[] = [];
  let denied = false;
  function fetch(path: string, init?: RequestInit) {
    if (denied) return Promise.resolve(new Response(null, { status: 403 }));
    if (path.endsWith("/lists")) return Promise.resolve(lists());
    if (path === "/api/v1/household/members")
      return Promise.resolve(
        Response.json({
          items: [
            { id: sam, display_name: "Sam", username: "sam", role: "member" },
            {
              id: "guest",
              display_name: "Guest",
              username: "guest",
              role: "guest",
            },
          ],
        }),
      );
    if (init?.method === "POST") {
      if (typeof init.body !== "string") throw new Error("Missing JSON body");
      if (path === "/api/tasks/v1/chores") {
        expect(JSON.parse(init.body)).toEqual({ ...bins, list_id: "chores" });
        items = [{ ...bins, id: "one" }];
      } else {
        expect(path).toBe("/api/tasks/v1/chores/one/complete");
        expect(JSON.parse(init.body)).toEqual({
          due_on: "2026-12-29",
          take_over: false,
        });
        items = [{ ...bins, id: "one", due_on: "2027-01-05" }];
      }
      return Promise.resolve(Response.json(items[0]));
    }
    return Promise.resolve(
      Response.json({
        items: path.includes("/chores?") ? items : [],
        next_cursor: null,
      }),
    );
  }
  function phone(accountId: string) {
    const ctx = createTestContext({ session: { accountId }, route: "/chores" });
    const { container } = render(Root, {
      ctx: { ...ctx, api: { ...ctx.api, fetch } },
    });
    return within(container);
  }
  return {
    phone,
    revoke() {
      denied = true;
    },
  };
}

test("weekly_chore_on_two_phones", async () => {
  const { phone } = household();
  const alex = phone("alex");
  await alex.findByText("Your list is empty.");
  await fireEvent.input(alex.getByLabelText("Task"), {
    target: { value: "Bins" },
  });
  await fireEvent.click(alex.getByLabelText("Repeat weekly"));
  await fireEvent.input(alex.getByLabelText("Due date"), {
    target: { value: "2026-12-29" },
  });
  await fireEvent.click(alex.getByRole("combobox", { name: "Assigned to" }));
  expect(alex.queryByText("Guest")).toBeNull();
  await fireEvent.click(alex.getByRole("option", { name: "Sam" }));
  await fireEvent.click(alex.getByText("Add"));
  await alex.findByText("Weekly · Sam · 2026-12-29");
  const second = phone(sam);
  await fireEvent.click(
    await second.findByRole("button", { name: "Complete Bins" }),
  );
  await second.findByText("Weekly · Sam · 2027-01-05");
  await fireEvent.click(alex.getByText("Refresh"));
  await alex.findByText("Weekly · Sam · 2027-01-05");
});

test("denied_chore_clears_names", async () => {
  const home = household();
  const view = home.phone(sam);
  await view.findByText("Your list is empty.");
  await fireEvent.click(view.getByLabelText("Repeat weekly"));
  await fireEvent.click(view.getByRole("combobox", { name: "Assigned to" }));
  await view.findByRole("option", { name: "Sam" });
  home.revoke();
  await fireEvent.click(view.getByText("Refresh"));
  await view.findByText(/access/i);
  expect(view.queryByText("Sam")).toBeNull();
});

test("late roster denial does not clear a newly opened shopping list", async () => {
  const ctx = createTestContext({ route: "/chores" });
  let deny!: (response: Response) => void;
  const roster = new Promise<Response>((resolve) => {
    deny = resolve;
  });
  let loading = false;
  function fetch(path: string) {
    if (path.endsWith("/lists")) return Promise.resolve(lists());
    if (path.endsWith("/members") && !loading) {
      loading = true;
      return roster;
    }
    const items = path.includes("/shopping?list_id=shopping")
      ? [{ id: "one", label: "Milk", revision: 0, checked: false }]
      : [];
    return Promise.resolve(Response.json({ items, next_cursor: null }));
  }
  const view = render(Root, { ctx: { ...ctx, api: { ...ctx.api, fetch } } });
  await waitFor(() => {
    expect(loading).toBe(true);
  });
  ctx.navigate("/shopping");
  await view.findByText("Milk");
  deny(new Response(null, { status: 403 }));
  await new Promise((resolve) => requestAnimationFrame(resolve));
  expect(view.getByText("Milk")).toBeTruthy();
});

test("a departed member requires explicit takeover", async () => {
  const ctx = createTestContext({ route: "/chores" });
  let body: BodyInit | null | undefined;
  function fetch(path: string, init?: RequestInit) {
    if (path.endsWith("/lists")) return Promise.resolve(lists());
    if (init?.method === "POST") body = init.body;
    return Promise.resolve(
      Response.json({
        items: path.includes("/chores?") ? [{ ...bins, id: "one" }] : [],
        next_cursor: null,
      }),
    );
  }
  const view = render(Root, { ctx: { ...ctx, api: { ...ctx.api, fetch } } });
  await view.findByText("Weekly · Unassigned · 2026-12-29");
  await fireEvent.click(
    view.getByRole("button", { name: "Complete and take over Bins" }),
  );
  expect(body).toBe(JSON.stringify({ due_on: "2026-12-29", take_over: true }));
});
