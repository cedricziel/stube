import { afterEach, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const album = (n: number) => ({
  id: `stube:photos:album:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  title: `Album ${String(n)}`,
  description: "",
  count: n,
  cover: null,
  role: "viewer",
  shared: true,
  never_opened: true,
  updated_at: "2026-07-12T10:00:00Z",
});

const mounted: (() => void)[] = [];
afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

it("the_switches_stay_in_one_row_with_their_numbers_on_a_phone", async () => {
  await page.viewport(390, 844);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: "/albums",
  });
  // Ten and more in each, the widest the numbers get in a real household.
  const items = Array.from({ length: 12 }, (_, n) => album(n + 1));
  ctx.api.fetch = () =>
    Promise.resolve(
      new Response(JSON.stringify({ items, next_cursor: null }), {
        headers: { "content-type": "application/json" },
      }),
    );
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());

  const buttons = () => [
    ...document.querySelectorAll<HTMLElement>(
      '[aria-label="Albums to show"] button',
    ),
  ];
  await waitFor(() => {
    expect(
      buttons().map((button) => /12\s*new/.test(button.textContent)),
    ).toEqual([true, true, false]);
  });

  const [mine, shared, links] = buttons().map((button) =>
    button.getBoundingClientRect(),
  );
  if (!mine || !shared || !links) throw new Error("expected three switches");
  // One row, which scrolls sideways where the numbers make it too long for the phone.
  expect(shared.top).toBe(mine.top);
  expect(links.top).toBe(mine.top);
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(390);
  for (const button of buttons())
    expect(button.scrollHeight).toBeLessThanOrEqual(button.clientHeight);
});
