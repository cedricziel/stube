import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const LIST = "/api/photos/v1/albums/left-behind";
const LONG = "Summer-at-the-lake-with-everyone-from-the-old-house";
const SECOND = "Garden 2025";
const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json" },
  });

const mounted: (() => void)[] = [];
afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

async function openAsOwner(width: number, height = 700): Promise<void> {
  await page.viewport(width, height);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: "/albums",
    session: {
      kind: "user",
      accountId: "0190aa00-0000-7000-8000-0000000000a1",
      householdId: "0190aa00-0000-7000-8000-0000000000c1",
      role: "owner",
      locale: "en-US",
    },
  });
  const answer = (target: string): Response => {
    const url = new URL(target, location.origin);
    if (url.pathname === LIST)
      return json({
        items: [
          {
            id: "stube:photos:album:00000000-0000-7000-8000-000000000001",
            title: import.meta.env["VITE_CAPTURE"] ? "Summer holiday" : LONG,
            left_by: "stube:core:account:0190aa00-0000-7000-8000-0000000000a2",
            everyone_in_household: true,
            people: null,
          },
          ...(import.meta.env["VITE_CAPTURE"]
            ? [
                {
                  id: "stube:photos:album:00000000-0000-7000-8000-000000000002",
                  title: SECOND,
                  left_by:
                    "stube:core:account:0190aa00-0000-7000-8000-0000000000a3",
                  everyone_in_household: false,
                  people: 2,
                },
              ]
            : []),
        ],
        next_cursor: null,
      });
    if (url.pathname === "/api/v1/household/former-members")
      return json({
        items: [
          {
            id: "stube:core:account:0190aa00-0000-7000-8000-0000000000a2",
            display_name: "Sam",
          },
        ],
        next_cursor: null,
      });
    return json({ items: [], next_cursor: null });
  };
  ctx.api.fetch = (target) => Promise.resolve(answer(target));
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
}

const button = (name: string) =>
  page.getByRole("button", { name, exact: true });
const dialog = () => document.querySelector<HTMLDialogElement>("dialog[open]");
const focused = () =>
  document.activeElement?.getAttribute("aria-label") ??
  document.activeElement?.textContent.trim();

/** Tabs until the control with this name has focus. */
async function tabTo(name: string): Promise<void> {
  for (let step = 0; step < 20 && focused() !== name; step += 1)
    await userEvent.tab();
  expect(focused()).toBe(name);
}

function fits(): void {
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(
    window.innerWidth,
  );
  for (const node of document.querySelectorAll(
    "h1, li, li button, dialog[open] button",
  )) {
    const box = node.getBoundingClientRect();
    expect(box.left).toBeGreaterThanOrEqual(0);
    expect(box.right).toBeLessThanOrEqual(window.innerWidth);
  }
}

/** Writes the guide's pictures: `VITE_CAPTURE=1 pnpm exec vitest run <this file>` from the root. */
describe.runIf(import.meta.env["VITE_CAPTURE"])("The guide's pictures", () => {
  const out = "../../../../../../docs/images/photos-getting-started";

  it("show the list and the question", async () => {
    document.documentElement.dataset["theme"] = "light";
    document.body.style.cssText =
      "margin:0;background:var(--surface);color:var(--ink)";
    await openAsOwner(720, 420);
    await userEvent.click(button("Albums left behind (2)"));
    await expect.element(button(`Delete: ${SECOND}`)).toBeVisible();
    await page.screenshot({
      element: document.body,
      path: `${out}/albums-left-behind-web.png`,
    });
    await page.viewport(320, 480);
    await userEvent.click(button(`Delete: ${SECOND}`));
    await waitFor(() => {
      expect(dialog()).not.toBeNull();
    });
    await Promise.all(
      document.getAnimations().map((animation) => animation.finished),
    );
    await page.screenshot({
      element: document.body,
      path: `${out}/albums-left-behind-web-delete.png`,
    });
  });
});

describe.each([320, 1280])("Albums left behind at %s px", (width) => {
  it("is_reached_asked_about_and_left_by_keyboard_and_fits", async () => {
    await openAsOwner(width);
    await waitFor(() =>
      expect.element(button("Albums left behind (1)")).toBeVisible(),
    );

    await tabTo("Albums left behind (1)");
    await userEvent.keyboard("{Enter}");
    await expect.element(button(`Delete: ${LONG}`)).toBeVisible();
    fits();

    await tabTo(`Delete: ${LONG}`);
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(dialog()).not.toBeNull();
    });
    expect(dialog()?.contains(document.activeElement)).toBe(true);
    fits();

    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(dialog()).toBeNull();
    });
    expect(focused()).toBe(`Delete: ${LONG}`);
    await expect.element(button("Back to Albums")).toBeVisible();

    await userEvent.tab({ shift: true });
    await tabTo("Back to Albums");
  });
});
