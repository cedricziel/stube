import "../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../web/packages/tokens/dist/typography.css";
import { createTestContext } from "@stube/sdk/testing";
import { cleanup, render, within } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import { page } from "vitest/browser";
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
    short: view.getByText("Shared with the household"),
  };
}

/** Lines of text that can be seen. */
const lines = (element: Element) =>
  element.getBoundingClientRect().height /
  Number.parseFloat(getComputedStyle(element).lineHeight);

test.each([1.5, 2])(
  "large_text_on_a_small_phone_says_shortly_who_sees_a_list: %s times",
  async (scale) => {
    largeText(scale);
    const { sentence, short } = await shopping(320);

    expect(short.checkVisibility()).toBe(true);
    // Inline text is as high as its letters.
    const said = short.closest("p");
    if (!said) throw new Error("no paragraph");
    expect(lines(said)).toBeLessThan(2.5);
    // A screen reader still says all of it.
    expect(sentence.checkVisibility()).toBe(true);
    expect(sentence.getBoundingClientRect().height).toBeLessThanOrEqual(1);
  },
);

test.each([
  ["the usual size on a small phone", 320, 1],
  ["large text in a wide window", 1280, 2],
])("a_list_says_who_sees_it_in_full: %s", async (_, width, scale) => {
  largeText(scale);
  const { sentence, short } = await shopping(width);

  expect(short.checkVisibility()).toBe(false);
  expect(sentence.getBoundingClientRect().height).toBeGreaterThan(10);
});
