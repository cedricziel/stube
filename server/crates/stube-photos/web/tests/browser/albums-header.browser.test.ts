import { screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { album, open, pageOf } from "../albums-helpers.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

afterEach(async () => {
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

const box = (element: Element) => element.getBoundingClientRect();
const middle = (element: Element) => box(element).top + box(element).height / 2;

async function openAt(width: number) {
  await page.viewport(width, 800);
  open("/albums", { albums: () => pageOf([album(1)]) });
  // The wide window's sidebar has a heading and a "New album" of the same names.
  await waitFor(() => {
    expect(document.querySelector("[data-albums-heading]")).not.toBeNull();
  });
  const title = document.querySelector("[data-albums-heading]");
  const head = title?.parentElement;
  if (!title || !head) throw new Error("expected the title line");
  const add = await within(head).findByRole("button", { name: "New album" });
  return { title, head, add };
}

it.each([
  [1440, "Album from assistant"],
  [390, "More album actions"],
  [320, "More album actions"],
])(
  "the_album_actions_sit_at_the_end_of_the_title_line_at_%d",
  async (width, name) => {
    const { title: heading, head, add } = await openAt(width);
    // On a phone the two tabs stand where the title would.
    const title = head.querySelector("nav") ?? heading;
    const review = await within(head).findByRole("button", { name });

    expect(Math.abs(middle(add) - middle(review))).toBeLessThan(2);
    // Below 390 px New album is a plus, so the tabs and actions share a line also at 320.
    expect(Math.abs(middle(review) - middle(title))).toBeLessThan(2);
    expect(box(review).left).toBeGreaterThan(box(title).right);
    expect(box(add).left - box(review).right).toBeGreaterThan(0);
    expect(box(add).left - box(review).right).toBeLessThan(24);
    expect(Math.abs(box(head).right - box(add).right)).toBeLessThan(1);
    expect(head.scrollWidth).toBeLessThanOrEqual(head.clientWidth);
  },
);

it("a_phone_reaches_the_suggestion_through_the_menu", async () => {
  const { head } = await openAt(390);
  expect(
    within(head).queryByRole("button", { name: "Album from assistant" }),
  ).toBeNull();

  const menu = await within(head).findByRole("button", {
    name: "More album actions",
  });
  // The same three dots Files draws for more actions.
  expect(menu.querySelector("use")?.getAttribute("href")).toMatch(
    /#icon-more$/,
  );
  await userEvent.click(menu);
  await userEvent.click(
    await screen.findByRole("menuitem", { name: "Album from assistant" }),
  );

  await screen.findByRole("dialog", {
    name: "Album suggested by your assistant",
  });
});
