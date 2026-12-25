import { createTestContext } from "@stube/sdk/testing";
import { render, fireEvent, within, cleanup } from "@testing-library/svelte";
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
        expect(JSON.parse(init.body)).toEqual(bins);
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
        items: path.endsWith("/chores") ? items : [],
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
  await fireEvent.input(alex.getByLabelText("Chore"), {
    target: { value: "Bins" },
  });
  await fireEvent.input(alex.getByLabelText("Due date"), {
    target: { value: "2026-12-29" },
  });
  await fireEvent.click(alex.getByRole("combobox"));
  expect(alex.queryByText("Guest")).toBeNull();
  await fireEvent.click(alex.getByRole("option", { name: "Sam" }));
  await fireEvent.click(alex.getByText("Assign weekly"));
  await alex.findByText("Sam · 2026-12-29");
  const second = phone(sam);
  await fireEvent.click(
    await second.findByRole("button", { name: "Complete Bins" }),
  );
  await second.findByText("Sam · 2027-01-05");
  await fireEvent.click(alex.getByText("Refresh"));
  await alex.findByText("Sam · 2027-01-05");
});

test("denied_chore_clears_names", async () => {
  const home = household();
  const view = home.phone(sam);
  await view.findByText("Your list is empty.");
  await fireEvent.click(view.getByRole("combobox"));
  await view.findByRole("option", { name: "Sam" });
  home.revoke();
  await fireEvent.click(view.getByText("Refresh"));
  await view.findByText(/access/i);
  expect(view.queryByText("Sam")).toBeNull();
});
