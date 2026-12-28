/// <reference types="vite/client" />
import { createTestContext } from "@stube/sdk/testing";
import { cleanup, render, fireEvent } from "@testing-library/svelte";
import { afterEach, test, expect } from "vitest";
import pickup from "../../../../../docs/calendar/pickup.ics?raw";
import Root from "../src/Root.svelte";

afterEach(cleanup);
const event = "/api/calendar/v1/events/0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";

/** Answers each deletion with the next status; 0 loses the connection. */
async function open(...answers: number[]) {
  const ctx = createTestContext();
  const deletes: { path: string; headers: Headers }[] = [];
  let gone = false;
  function fetch(path: string, init?: RequestInit) {
    if (init?.method === "DELETE") {
      deletes.push({ path, headers: new Headers(init.headers) });
      const status = answers.shift() ?? 204;
      if (!status) return Promise.reject(new Error("Lost connection"));
      gone = status === 204;
      return Promise.resolve(
        gone
          ? new Response(null, { status })
          : Response.json(
              { title: "Refused" },
              {
                status,
                headers: { "Content-Type": "application/problem+json" },
              },
            ),
      );
    }
    return Promise.resolve(
      Response.json(
        path.endsWith("/events")
          ? {
              ids: gone ? [] : ["stube:calendar:event:" + event.slice(-36)],
            }
          : { ical: pickup, etag: '"current"' },
      ),
    );
  }
  const view = render(Root, { ctx: { ...ctx, api: { ...ctx.api, fetch } } });
  const [first] = await view.findAllByRole("button", {
    name: /^Delete Practice pickup/,
  });
  if (!first) throw new Error("Missing Delete");
  await fireEvent.click(first);
  const dialog = await view.findByRole("dialog");
  expect(dialog.textContent).toContain("all its days");
  const confirm = () =>
    fireEvent.click(view.getByRole("button", { name: "Delete event" }));
  return { view, deletes, confirm };
}

test("asks before deleting and restores the list on failure", async () => {
  const { view, deletes, confirm } = await open(0, 204);
  expect(deletes).toHaveLength(0);
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  expect(deletes).toHaveLength(0);
  expect(view.getAllByText("Practice pickup")).toHaveLength(3);

  const again = view.getAllByRole("button", { name: /^Delete Practice/ })[1];
  if (!again) throw new Error("Missing Delete");
  await fireEvent.click(again);
  await confirm();
  expect((await view.findByRole("alert")).textContent).toContain("Try again");
  expect(view.getAllByText("Practice pickup")).toHaveLength(3);

  await confirm();
  await view.findByText("No shared events");
  expect(deletes).toHaveLength(2);
  expect(deletes[0]?.path).toBe(event);
  expect(deletes[0]?.headers.get("If-Match")).toBe('"current"');
  const key = deletes[0]?.headers.get("Idempotency-Key");
  expect(key).toBeTruthy();
  expect(deletes[1]?.headers.get("Idempotency-Key")).toBe(key);
});

test("keeps an event that someone changed in the meantime", async () => {
  const { view, confirm } = await open(412);
  await confirm();
  await view.findByText(/was changed in the meantime/);
  expect(await view.findAllByText("Practice pickup")).toHaveLength(3);
  expect(view.queryByRole("dialog")).toBeNull();
});

test("denied deletion clears the calendar", async () => {
  const { view, confirm } = await open(403);
  await confirm();
  await view.findByText("Refused");
  expect(view.queryByText("Practice pickup")).toBeNull();
});
