import "@stube/tokens/tokens.css";
import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import BottomBar from "../../src/dock/BottomBar.svelte";
import CompactDesktop from "./CompactDesktop.svelte";
import { filesFixture, windowsFixture } from "../fixtures.ts";

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  await page.viewport(1280, 800);
});

/** A desktop that follows the compact breakpoint, with two Files windows. */
function show() {
  const windows = windowsFixture();
  const files = filesFixture();
  const ids = [0, 1].map(() => windows.open(files, { newWindow: true }) ?? "");
  const target = document.createElement("div");
  target.style.cssText = "position: fixed; inset: 0";
  document.body.append(target);
  const view = mount(CompactDesktop, {
    target,
    props: {
      windows,
      content: createRawSnippet(() => ({ render: () => "<p>Content</p>" })),
    },
  });
  cleanup.push(() => unmount(view));
  flushSync();
  return { windows, ids, target };
}

const frames = (): HTMLElement[] => [
  ...document.querySelectorAll<HTMLElement>("[data-window]"),
];
const visible = (): HTMLElement[] => frames().filter((f) => !f.hidden);

describe("compact mode", () => {
  it("a_switch_in_a_bottom_bar_popover_keeps_its_shape", async () => {
    await page.viewport(390, 844);
    const view = mount(BottomBar, {
      target: document.body,
      props: {
        windows: windowsFixture(),
        onhome: vi.fn(),
        onsearch: vi.fn(),
        end: createRawSnippet(() => ({
          render: () =>
            '<button type="button" role="switch" style="width: 40px; height: 24px"></button>',
        })),
      },
    });
    cleanup.push(() => unmount(view));
    flushSync();

    const box = document.querySelector("[role='switch']");

    expect(box?.getBoundingClientRect().height).toBe(24);
  });

  it("only_one_app_visible", async () => {
    await page.viewport(390, 844);
    const { ids, target } = show();
    await vi.waitFor(() => {
      expect(visible().map((f) => f.dataset["window"])).toEqual([ids[1]]);
    });
    const [frame] = visible();
    expect(frame?.getBoundingClientRect().width).toBe(
      target.getBoundingClientRect().width,
    );
    expect(frames().find((f) => f.hidden)?.inert).toBe(true);
  });

  it("growing_viewport_turns_apps_into_windows_without_remount", async () => {
    await page.viewport(560, 800);
    show();
    await vi.waitFor(() => {
      expect(visible()).toHaveLength(1);
    });
    const contents = [...document.querySelectorAll("[data-window] p")];

    await page.viewport(1200, 800);
    await vi.waitFor(() => {
      expect(visible()).toHaveLength(2);
    });
    expect([...document.querySelectorAll("[data-window] p")]).toEqual(contents);
    expect(
      contents.every((p) => p.isConnected),
      "same content",
    ).toBe(true);
    const widths = frames().map((f) => f.getBoundingClientRect().width);
    expect(Math.max(...widths), "placed as windows").toBeLessThan(1200);
  });
});
