import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const tile = (n: number) => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  archived: false,
  thumbhash: null,
  thumb_v: "v1",
});

const mounted: (() => void)[] = [];

afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), { headers: { "content-type": "application/json", etag } });

async function openViewer() {
  await page.viewport(390, 844);
  const items = [tile(1), tile(2), tile(3)];
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.api.fetch = (path) => {
    const url = new URL(path, location.origin);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(json({ buckets: [{ key: "2026-07", count: 3, etag: '"b"' }] }, '"l"'));
    if (url.pathname === "/api/photos/v1/timeline/buckets/2026-07")
      return Promise.resolve(json({ items }, '"c"'));
    return Promise.resolve(new Response(null, { status: 404 }));
  };
  const handle = mount(element, ctx);
  element.style.height = "100vh";
  mounted.push(() => {
    void handle.unmount();
  });
  await waitFor(() => {
    expect(document.querySelectorAll('[role="option"]')).toHaveLength(3);
    expect(document.querySelector('[data-month-key="2026-07"]')?.getAttribute("data-loaded")).toBe("true");
  });
  await userEvent.click(document.querySelectorAll<HTMLElement>('[role="option"]')[0] ?? element);
  const dialog = await screen.findByRole("dialog");
  await waitFor(() => {
    expect(dialog.textContent).toContain("1 of 3 loaded");
  });
  return dialog;
}

/** A one-finger drag on the stage, as the browser reports a touch: a press, then a lift. */
async function touchDrag(dialog: HTMLElement, dx: number, dy: number) {
  const stage = dialog.querySelector(".stage");
  if (!stage) throw new Error("expected the stage");
  const box = stage.getBoundingClientRect();
  const x = box.left + box.width / 2;
  const y = box.top + box.height / 2;
  const init = { pointerId: 7, pointerType: "touch", isPrimary: true, bubbles: true, cancelable: true };
  stage.dispatchEvent(new PointerEvent("pointerdown", { ...init, clientX: x, clientY: y }));
  await new Promise((resolve) => setTimeout(resolve, 60));
  stage.dispatchEvent(new PointerEvent("pointerup", { ...init, clientX: x + dx, clientY: y + dy }));
}

describe("Photos viewer swipe in a real browser", () => {
  it("touch_swipe_navigates_at_390", async () => {
    const dialog = await openViewer();

    await touchDrag(dialog, -120, 8);
    await waitFor(() => {
      expect(dialog.textContent).toContain("2 of 3 loaded");
    });

    await touchDrag(dialog, 120, -8);
    await waitFor(() => {
      expect(dialog.textContent).toContain("1 of 3 loaded");
    });
    expect(dialog.contains(document.activeElement)).toBe(true);
    // The stage keeps the page's vertical pan to the browser.
    expect(getComputedStyle(dialog.querySelector(".stage") ?? dialog).touchAction).toBe("pan-y");
  });

  it("vertical_touch_drag_does_not_navigate", async () => {
    const dialog = await openViewer();

    await touchDrag(dialog, 12, -220);
    await touchDrag(dialog, -20, 0);
    await new Promise((resolve) => setTimeout(resolve, 100));

    expect(dialog.textContent).toContain("1 of 3 loaded");
  });
});
