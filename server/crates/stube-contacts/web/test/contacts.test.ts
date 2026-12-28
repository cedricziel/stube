import "../../../../../web/packages/tokens/dist/tokens.css";
import { createTestContext } from "@stube/sdk/testing";
import { render, cleanup, fireEvent, within } from "@testing-library/svelte";
import axe from "axe-core";
import { test, afterEach, expect, vi } from "vitest";
import Root from "../src/Root.svelte";

afterEach(cleanup);
const shop = {
  href: "shop.vcf",
  revision: "one",
  name: "Corner shop",
  phone: "+1 202 555 0100",
};
const school = {
  ...shop,
  href: "school.vcf",
  name: "School office",
  phone: null,
};
function mount(fetch: typeof window.fetch) {
  const base = createTestContext();
  const ctx = { ...base, api: { ...base.api, fetch } };
  const { container } = render(Root, { ctx });
  return { view: within(container), container, ctx };
}
test("finds shared numbers and clears on denial", async () => {
  const fetch = vi
    .fn<typeof window.fetch>()
    .mockResolvedValueOnce(Response.json({ items: [shop], next_cursor: "a/b" }))
    .mockResolvedValueOnce(
      Response.json({ items: [school], next_cursor: null }),
    )
    .mockResolvedValueOnce(new Response(null, { status: 403 }));
  const { view, container } = mount(fetch);
  await view.findByText(school.name);
  expect(fetch.mock.calls[1]?.[0]).toBe("/api/contacts/v1/cards?cursor=a%2Fb");
  expect((await axe.run(container)).violations.map((v) => v.id)).toEqual([]);
  const field = view.getByRole("searchbox");
  await fireEvent.input(field, { target: { value: "5550100" } });
  expect(view.queryByText(school.name)).toBeNull();
  expect(view.getByText(shop.phone)).toBeTruthy();
  await fireEvent.input(field, { target: { value: "SCHOOL" } });
  expect(view.getByText(school.name)).toBeTruthy();
  await fireEvent.click(view.getByText("Refresh"));
  await view.findByRole("alert");
  expect(view.queryByText(school.name)).toBeNull();
  expect(view.queryByRole("searchbox")).toBeNull();
});

const pageOf = (...items: (typeof shop)[]) =>
  Response.json({ items, next_cursor: null });
test("creates and corrects a shared number", async () => {
  const fetch = vi
    .fn<typeof window.fetch>()
    .mockResolvedValueOnce(pageOf())
    .mockRejectedValueOnce(new Error("lost reply"))
    .mockResolvedValueOnce(Response.json(shop, { status: 201 }))
    .mockResolvedValueOnce(pageOf(shop))
    .mockResolvedValueOnce(Response.json({ ...shop, phone: "123" }))
    .mockResolvedValueOnce(pageOf({ ...shop, phone: "123" }));
  const { view } = mount(fetch);
  await fireEvent.click(await view.findByText("New contact"));
  await fireEvent.input(view.getByLabelText("Name"), {
    target: { value: shop.name },
  });
  await fireEvent.input(view.getByLabelText("Phone number"), {
    target: { value: shop.phone },
  });
  await fireEvent.click(view.getByText("Share contact"));
  await fireEvent.click(await view.findByText("Retry save"));
  await view.findByText(shop.phone);
  const key = (i: number) =>
    new Headers(fetch.mock.calls[i]?.[1]?.headers).get("Idempotency-Key");
  expect(key(1)).toBeTruthy();
  expect(key(1)).toBe(key(2));
  expect(fetch.mock.calls[1]?.[1]?.body).toBe(
    JSON.stringify({ name: shop.name, phone: shop.phone }),
  );
  await fireEvent.click(view.getByText("Edit"));
  await fireEvent.input(view.getByLabelText("Phone number"), {
    target: { value: "123" },
  });
  await fireEvent.click(view.getByText("Save number"));
  await view.findByText("123");
  expect(fetch.mock.calls[4]?.[0]).toBe("/api/contacts/v1/cards/phone");
  expect(fetch.mock.calls[4]?.[1]?.body).toBe(
    JSON.stringify({ href: shop.href, revision: shop.revision, phone: "123" }),
  );
});
test("a stale edit reloads and a denied save clears the draft", async () => {
  const fetch = vi
    .fn<typeof window.fetch>()
    .mockResolvedValueOnce(pageOf(shop))
    .mockResolvedValueOnce(new Response(null, { status: 412 }))
    .mockResolvedValueOnce(pageOf({ ...shop, phone: "456" }))
    .mockResolvedValueOnce(new Response(null, { status: 403 }));
  const { view } = mount(fetch);
  await fireEvent.click(await view.findByText("Edit"));
  await fireEvent.click(view.getByText("Save number"));
  await view.findByText(/changed elsewhere/);
  await view.findByText("456");
  await fireEvent.click(view.getByText("Edit"));
  await fireEvent.click(view.getByText("Save number"));
  await view.findByText(/no longer have access/);
  expect(view.queryByText(shop.name)).toBeNull();
  expect(view.queryByLabelText("Phone number")).toBeNull();
});

test("failed refresh hides the previous number", async () => {
  const fetch = vi
    .fn<typeof window.fetch>()
    .mockResolvedValueOnce(pageOf(shop))
    .mockRejectedValueOnce(new Error("offline"));
  const { view } = mount(fetch);
  await fireEvent.click(await view.findByText("Edit"));
  await fireEvent.click(view.getByText("Refresh"));
  await view.findByRole("alert");
  expect(view.queryByText(shop.name)).toBeNull();
  expect(view.queryByLabelText("Phone number")).toBeNull();
});

test("expired retry checks the list without creating a duplicate", async () => {
  const fetch = vi
    .fn<typeof window.fetch>()
    .mockResolvedValueOnce(pageOf())
    .mockRejectedValueOnce(new Error("lost"))
    .mockResolvedValueOnce(pageOf(shop));
  const { view } = mount(fetch);
  await fireEvent.click(await view.findByText("New contact"));
  await fireEvent.input(view.getByLabelText("Name"), {
    target: { value: shop.name },
  });
  await fireEvent.input(view.getByLabelText("Phone number"), {
    target: { value: shop.phone },
  });
  await fireEvent.click(view.getByText("Share contact"));
  const retry = await view.findByText("Retry save");
  const now = vi.spyOn(Date, "now").mockReturnValue(Date.now() + 86400000);
  try {
    await fireEvent.click(retry);
    await view.findByText(shop.name);
  } finally {
    now.mockRestore();
  }
  expect(
    fetch.mock.calls.filter(([, init]) => init?.method === "POST"),
  ).toHaveLength(1);
});

test("connect_a_phone_opens_settings", async () => {
  const { view, ctx } = mount(() => Promise.resolve(pageOf(shop)));
  await fireEvent.click(await view.findByText("Connect a phone"));
  expect(ctx.calls.openModule).toEqual([
    {
      moduleId: "system:settings",
      path: "/app-passwords?connect=contacts",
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
  const { view } = mount(() =>
    Promise.resolve(new Response(null, { status: 403 })),
  );
  await view.findByRole("alert");
  expect(view.queryByText("Connect a phone")).toBeNull();
});
