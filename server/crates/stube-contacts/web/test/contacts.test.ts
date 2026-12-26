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
  const ctx = createTestContext();
  const { container } = render(Root, {
    ctx: { ...ctx, api: { ...ctx.api, fetch } },
  });
  return { view: within(container), container };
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
