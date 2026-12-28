import { cleanup, fireEvent } from "@testing-library/svelte";
import { afterEach, expect, test, vi } from "vitest";
import { Fake } from "./fake.ts";

afterEach(cleanup);

test("connect_a_phone_opens_settings", async () => {
  const fake = new Fake();
  const view = fake.open();
  const { ctx } = fake;
  await fireEvent.click(await view.findByText("Connect a phone"));
  expect(ctx.calls.openModule).toEqual([
    {
      moduleId: "system:settings",
      path: "/app-passwords?connect=calendar",
    },
  ]);
  // A host that cannot open Settings says where to go instead.
  ctx.openModule = () => Promise.reject(new Error("unavailable"));
  await fireEvent.click(view.getByText("Connect a phone"));
  await vi.waitFor(() => {
    expect(ctx.calls.toast[0]?.message).toContain("Settings on the web");
  });
  // At the window limit the desktop already said why.
  ctx.calls.toast.length = 0;
  ctx.openModule = () =>
    Promise.reject(new DOMException("limit", "QuotaExceededError"));
  await fireEvent.click(view.getByText("Connect a phone"));
  await Promise.resolve();
  expect(ctx.calls.toast).toEqual([]);
});

test("connect_a_phone_needs_access", async () => {
  const fake = new Fake();
  const view = fake.open();
  await view.findByText("Connect a phone");
  fake.denied = 403;
  await fireEvent.click(view.getByText("Refresh"));
  await view.findByText("Access revoked");
  expect(view.queryByText("Connect a phone")).toBeNull();
});
