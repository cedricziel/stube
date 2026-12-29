import { lists } from "./fixtures.ts";
import { createTestContext } from "@stube/sdk/testing";
import {
  render,
  fireEvent,
  within,
  cleanup,
  waitFor,
} from "@testing-library/svelte";
import { afterEach, test, expect, vi } from "vitest";
import Root from "../src/Root.svelte";

afterEach(cleanup);
const milk = { id: "one", label: "Milk", checked: false, revision: 0 };
const page = (items: (typeof milk)[]) =>
  Response.json({ items, next_cursor: null });
function phone(
  fetch: (path: string, init?: RequestInit) => Promise<Response>,
  accountId = "alex",
) {
  const ctx = createTestContext({ session: { accountId } });
  const { container } = render(Root, {
    ctx: {
      ...ctx,
      api: {
        ...ctx.api,
        fetch: (path: string, init?: RequestInit) =>
          path.endsWith("/lists")
            ? Promise.resolve(lists())
            : path.includes("/chores?") || path.endsWith("/members")
              ? Promise.resolve(page([]))
              : fetch(path, init),
      },
    },
  });
  return within(container);
}

test("shopping_phone_shows_confirmed_state", async () => {
  const fetch = vi
    .fn<typeof window.fetch>()
    .mockResolvedValueOnce(page([milk]))
    .mockRejectedValueOnce(new Error("lost"))
    .mockResolvedValueOnce(new Response(null, { status: 409 }))
    .mockResolvedValueOnce(page([milk]))
    .mockResolvedValueOnce(Response.json(milk))
    .mockResolvedValueOnce(page([{ ...milk, checked: true, revision: 1 }]));
  const view = phone(fetch);
  await view.findByText(/except guests/i);
  await fireEvent.click(
    await view.findByRole("button", { name: "Complete Milk" }),
  );
  const retry = await view.findByText("Retry");
  expect(view.queryByText("Completed (1)")).toBeNull();
  await fireEvent.click(retry);
  await fireEvent.click(await view.findByText("Retry"));
  await view.findByText("Completed (1)");
  const key = (i: number) =>
    new Headers(fetch.mock.calls[i]?.[1]?.headers).get("Idempotency-Key");
  expect(key(1)).toBeTruthy();
  expect(key(2)).toBe(key(1));
  expect(key(4)).toBe(key(1));
});

test("asks_for_200_rows_at_once", async () => {
  const asked: string[] = [];
  const { api, ...ctx } = createTestContext({ session: { accountId: "alex" } });
  const fetch = (path: string) => {
    asked.push(path);
    if (path.endsWith("/lists")) return Promise.resolve(lists());
    const first = path.includes("/shopping?") && !path.includes("cursor=");
    return Promise.resolve(
      Response.json({
        items: path.includes("/shopping?")
          ? [first ? milk : { ...milk, id: "two", label: "Bread" }]
          : [],
        next_cursor: first ? "next" : null,
      }),
    );
  };
  const { container } = render(Root, {
    ctx: { ...ctx, api: { ...api, fetch } },
  });
  const view = within(container);
  await view.findByRole("button", { name: "Complete Bread" });
  view.getByRole("button", { name: "Complete Milk" });
  const limits = (kind: string) =>
    asked
      .map((path) => new URL(path, "http://stube.test"))
      .filter((url) => url.pathname.endsWith(kind))
      .map(({ searchParams }) => [
        searchParams.get("limit"),
        searchParams.get("cursor"),
      ]);
  expect(limits("/shopping")).toEqual([
    ["200", null],
    ["200", "next"],
  ]);
  expect(limits("/chores")).toEqual([["200", null]]);
});

test("denial_discards_late_response", async () => {
  let finish!: (r: Response) => void;
  const late = new Promise<Response>((resolve) => {
    finish = resolve;
  });
  const fetch = vi
    .fn<typeof window.fetch>()
    .mockResolvedValueOnce(page([milk]))
    .mockReturnValueOnce(late)
    .mockResolvedValueOnce(new Response(null, { status: 403 }));
  const view = phone(fetch);
  await view.findByText("Milk");
  await fireEvent.click(view.getByText("Refresh"));
  await waitFor(() => {
    expect(fetch).toHaveBeenCalledTimes(2);
  });
  await fireEvent(document, new Event("visibilitychange"));
  await view.findByText(/access/i);
  finish(page([milk]));
  await fireEvent(document, new Event("visibilitychange"));
  await waitFor(() => {
    expect(view.queryByText("Milk")).toBeNull();
  });
});

test("two_members_confirm_purchase", async () => {
  let items: (typeof milk)[] = [];
  function fetch(path: string, init?: RequestInit) {
    if (init?.method === "POST") {
      expect(init.body).toBe(
        JSON.stringify({ label: "Milk", list_id: "shopping" }),
      );
      items = [milk];
    } else if (init?.method === "PUT") {
      expect(path).toBe("/api/tasks/v1/shopping/one/checked");
      expect(init.body).toBe(JSON.stringify({ checked: true, revision: 0 }));
      items = [{ ...milk, checked: true, revision: 1 }];
    } else return Promise.resolve(page(items));
    return Promise.resolve(Response.json(items[0]));
  }
  const alex = phone(fetch);
  await alex.findByText("Your list is empty.");
  await fireEvent.input(alex.getByLabelText("Task"), {
    target: { value: "Milk" },
  });
  await fireEvent.click(alex.getByText("Add"));
  await alex.findByText("Milk");
  const sam = phone(fetch, "sam");
  await fireEvent.click(
    await sam.findByRole("button", { name: "Complete Milk" }),
  );
  await sam.findByText("Completed (1)");
  expect(alex.queryByText("Completed (1)")).toBeNull();
  await fireEvent.click(alex.getByText("Refresh"));
  await alex.findByRole("button", { name: "Undo Milk" });
});

test("in-flight add retains its key through a failed refresh", async () => {
  const fetch = vi
    .fn<typeof window.fetch>()
    .mockResolvedValueOnce(page([]))
    .mockRejectedValueOnce(new Error("lost"))
    .mockResolvedValueOnce(new Response(null, { status: 409 }))
    .mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValueOnce(Response.json(milk))
    .mockResolvedValueOnce(page([milk]));
  const view = phone(fetch);
  await view.findByText("Your list is empty.");
  await fireEvent.input(view.getByLabelText("Task"), {
    target: { value: "Milk" },
  });
  await fireEvent.click(view.getByText("Add"));
  await fireEvent.click(await view.findByText("Retry"));
  await fireEvent.click(view.getByText("Refresh"));
  await view.findByText(/out of date/);
  await fireEvent.click(view.getByText("Retry"));
  await view.findByText("Milk");
  const keys = [1, 2, 4].map((i) =>
    new Headers(fetch.mock.calls[i]?.[1]?.headers).get("Idempotency-Key"),
  );
  expect(new Set(keys).size).toBe(1);
});

test("shell focus refreshes purchases and discards revoked access", async () => {
  const ctx = createTestContext();
  let change!: (window: typeof ctx.window) => void;
  const fetch = vi
    .fn<typeof window.fetch>()
    .mockResolvedValueOnce(page([milk]))
    .mockResolvedValueOnce(page([{ ...milk, checked: true }]))
    .mockResolvedValueOnce(new Response(null, { status: 403 }));
  const view = render(Root, {
    ctx: {
      ...ctx,
      api: {
        ...ctx.api,
        fetch: (path: string, init?: RequestInit) =>
          path.endsWith("/lists")
            ? Promise.resolve(lists())
            : path.includes("/chores?") || path.endsWith("/members")
              ? Promise.resolve(page([]))
              : fetch(path, init),
      },
      window: {
        ...ctx.window,
        onStateChange(cb: typeof change) {
          change = cb;
          return () => undefined;
        },
      },
    },
  });
  await view.findByText("Milk");
  function resume() {
    change({ ...ctx.window, focused: false });
    change(ctx.window);
  }
  resume();
  await view.findByText("Completed (1)");
  resume();
  await view.findByText(/access/i);
  expect(view.queryByText("Milk")).toBeNull();
});
