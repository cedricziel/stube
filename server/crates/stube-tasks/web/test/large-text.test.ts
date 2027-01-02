import "../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../web/packages/tokens/dist/typography.css";
import { createTestContext } from "@stube/sdk/testing";
import { cleanup, render, within } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import { largeText } from "../../../../../web/packages/ui/test/large-text.ts";
import Root from "../src/Root.svelte";
import { lists } from "./fixtures.ts";

afterEach(async () => {
  cleanup();
  document.documentElement.removeAttribute("style");
  document.body.removeAttribute("style");
  await page.viewport(360, 740);
});

async function shopping(width: number) {
  await page.viewport(width, 640);
  document.body.style.margin = "0";
  const ctx = createTestContext({ route: "/shopping" });
  const fetch = (path: string) =>
    Promise.resolve(
      path.endsWith("/lists")
        ? lists()
        : Response.json({ items: [], next_cursor: null }),
    );
  const { container } = render(Root, {
    ctx: { ...ctx, api: { ...ctx.api, fetch } },
  });
  const view = within(container);
  return {
    sentence: await view.findByText(/^Everyone in this household except/),
    short: view.getByRole("button", {
      name: "Shared with the household",
      hidden: true,
    }),
  };
}

test.each([1, 1.5, 2])(
  "a_phone_says_shortly_who_sees_a_list_and_opens_the_sentence: %s times",
  async (scale) => {
    largeText(scale);
    const { sentence, short } = await shopping(320);

    expect(short.checkVisibility()).toBe(true);
    expect(sentence.checkVisibility()).toBe(false);
    // A screen reader still says all of it.
    await expect.element(short).toHaveAccessibleDescription(/^Everyone in/);

    await userEvent.click(short);
    expect(sentence.checkVisibility()).toBe(true);
    expect(sentence.getBoundingClientRect().height).toBeGreaterThan(10);
    await userEvent.click(short);
    expect(sentence.checkVisibility()).toBe(false);
  },
);

test.each([
  ["a wide window", 1280, 1],
  ["large text in a wide window", 1280, 2],
])("a_list_says_who_sees_it_in_full: %s", async (_, width, scale) => {
  largeText(scale);
  const { sentence, short } = await shopping(width);

  expect(short.checkVisibility()).toBe(false);
  expect(sentence.getBoundingClientRect().height).toBeGreaterThan(10);
});
