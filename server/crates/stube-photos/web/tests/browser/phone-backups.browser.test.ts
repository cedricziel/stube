import { expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

it("opens phone status by keyboard and returns to the timeline", async () => {
  await page.viewport(375, 740);
  const el = document.createElement("div");
  el.style.height = "100vh";
  document.body.append(el);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: "/albums",
  });
  ctx.api.fetch = (path) =>
    Promise.resolve(
      Response.json(
        path.endsWith("phone-backups")
          ? {
              reports: [
                {
                  device_id: "0190aa00-0000-7000-8000-0000000000a1",
                  observed_ms: Date.now(),
                  last_completed_ms: Date.now() - 90_000_000,
                  completed: false,
                  done: 12,
                  failed: 1,
                  queued: 2,
                  skipped: 3,
                  unread_shared: 4,
                },
              ],
            }
          : { buckets: [], items: [], next_cursor: null },
      ),
    );
  const handle = mount(el, ctx);
  try {
    const button = page.getByRole("button", {
      name: /Phone backups|phones? /i,
    });
    await expect.element(button).toBeVisible();
    (button.element() as HTMLElement).focus();
    await userEvent.keyboard("{Enter}");
    await expect.element(page.getByText(/1 failed/)).toBeVisible();
    const modal = document.querySelector("dialog[open]");
    expect(modal?.scrollWidth).toBeLessThanOrEqual(modal?.clientWidth ?? 0);
    if (import.meta.env["VITE_CAPTURE"]) {
      for (const theme of ["light", "dark"]) {
        document.documentElement.dataset["theme"] = theme;
        await page.screenshot({
          element: document.body,
          path: `phone-${theme}.png`,
        });
      }
    }
    await userEvent.keyboard("{Escape}");
    await expect.element(button).toHaveFocus();
  } finally {
    await handle.unmount();
    el.remove();
  }
});
