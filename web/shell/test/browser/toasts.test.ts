import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Toasts } from "../../src/context/toasts.ts";
import ToastRegion from "../../src/context/ToastRegion.svelte";

afterEach(() => {
  document.body.replaceChildren();
});

describe("toast region", () => {
  it("shows_toasts_and_dismisses_them_after_the_timeout", async () => {
    const toasts = new Toasts();
    toasts.show("Saved");
    const view = mount(ToastRegion, {
      target: document.body,
      props: { toasts, timeoutMs: 50 },
    });
    flushSync();
    const region = document.querySelector('[aria-live="polite"]');
    expect(region?.textContent).toContain("Saved");
    const run = vi.fn();
    toasts.show("Moved to Trash", { action: { label: "Undo", run } });
    flushSync();
    await vi.waitFor(() => {
      expect(region?.textContent).not.toContain("Saved");
    });
    // A toast with an action waits for the person.
    expect(region?.textContent).toContain("Moved to Trash");
    const undo = [...document.querySelectorAll("button")].find(
      (b) => b.textContent.trim() === "Undo",
    );
    undo?.click();
    flushSync();
    expect(run).toHaveBeenCalledOnce();
    expect(region?.textContent).not.toContain("Moved to Trash");
    await unmount(view);
  });
});
