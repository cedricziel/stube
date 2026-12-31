import { createTestContext } from "@stube/sdk/testing";
import { cleanup, fireEvent, render, waitFor, within } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import Root from "../src/Root.svelte";
import { lists } from "./fixtures.ts";

afterEach(cleanup);

function open(refuses = false) {
  const ctx = createTestContext({ route: "/shopping" });
  const fetch = (path: string) =>
    Promise.resolve(
      refuses
        ? Response.json(
            { type: "urn:stube:problem:forbidden", title: "No", status: 403 },
            {
              status: 403,
              headers: { "content-type": "application/problem+json" },
            },
          )
        : path.endsWith("/lists")
          ? lists()
          : Response.json({ items: [], next_cursor: null }),
    );
  const host = { ...ctx, api: { ...ctx.api, fetch } };
  const { container } = render(Root, { ctx: host });
  const view = within(container);
  const connect = async () =>
    fireEvent.click(await view.findByRole("button", { name: "Connect a phone" }));
  return { ctx, host, view, connect };
}

test("connect_a_phone_opens_settings", async () => {
  const { ctx, host, connect } = open();
  await connect();
  expect(ctx.calls.openModule).toEqual([
    { moduleId: "system:settings", path: "/app-passwords?connect=tasks" },
  ]);
  // A host that cannot open Settings says where to go instead.
  host.openModule = () => Promise.reject(new Error("unavailable"));
  await connect();
  await waitFor(() => {
    expect(ctx.calls.toast[0]?.message).toContain("Settings on the web");
  });
  // At the window limit the desktop already said why.
  ctx.calls.toast.length = 0;
  host.openModule = () =>
    Promise.reject(new DOMException("limit", "QuotaExceededError"));
  await connect();
  await Promise.resolve();
  expect(ctx.calls.toast).toEqual([]);
});

test("connect_a_phone_needs_access", async () => {
  const { view } = open(true);
  await view.findByText("You no longer have access to this list.");
  expect(view.queryByText("Connect a phone")).toBeNull();
});
