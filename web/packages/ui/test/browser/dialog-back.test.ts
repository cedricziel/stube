import { cleanup, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { userEvent } from "vitest/browser";
import DialogHarness from "./DialogHarness.svelte";
import "../../src/layers.ts";

/** What the page's own entry holds, so a step past it would show. */
const at = () => (history.state as { at?: string } | null)?.at;

async function back(): Promise<void> {
  const stepped = new Promise((done) => {
    window.addEventListener("popstate", done, { once: true });
  });
  history.back();
  await stepped;
}

beforeEach(() => {
  history.pushState({ at: "before" }, "");
  history.pushState({ at: "screen" }, "");
});
afterEach(async () => {
  cleanup();
  await new Promise((done) => setTimeout(done, 50));
});

const open = () =>
  userEvent.click(screen.getByRole("button", { name: "Rename" }));

describe("a dialog and Back", () => {
  it("back_closes_the_dialog_and_stays_on_the_screen", async () => {
    render(DialogHarness);
    await open();
    await back();
    await vi.waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(at()).toBe("screen");
  });

  it("closing_it_otherwise_leaves_no_step_behind", async () => {
    render(DialogHarness);
    await open();
    await userEvent.keyboard("{Escape}");
    await vi.waitFor(() => {
      expect(at()).toBe("screen");
      expect(history.state).not.toHaveProperty("stube:layer");
    });
    await back();
    expect(at()).toBe("before");
  });

  it("a_locked_dialog_stays_open_on_back", async () => {
    render(DialogHarness, { locked: true });
    await open();
    await back();
    await new Promise((done) => setTimeout(done, 50));
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(at()).toBe("screen");
    expect(history.state).toHaveProperty("stube:layer");
  });
});
