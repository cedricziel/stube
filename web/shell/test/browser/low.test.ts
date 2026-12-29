import "@stube/tokens/tokens.css";
import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { page } from "vitest/browser";
import CompactDesktop from "./CompactDesktop.svelte";
import { filesFixture, windowsFixture } from "../fixtures.ts";

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  await page.viewport(1280, 800);
});

/** An iPhone held sideways, whose keyboard only shrinks the visual viewport. */
function phone() {
  const seen = Object.assign(new EventTarget(), { height: 338, scale: 1 });
  const real = window.visualViewport;
  const matches = window.matchMedia.bind(window);
  Object.defineProperty(window, "visualViewport", {
    value: seen,
    configurable: true,
  });
  window.matchMedia = (query) =>
    query === "(pointer: coarse)" ? matches("all") : matches(query);
  cleanup.push(() => {
    Object.defineProperty(window, "visualViewport", {
      value: real,
      configurable: true,
    });
    window.matchMedia = matches;
  });
  return (height: number, scale = 1): void => {
    Object.assign(seen, { height, scale });
    seen.dispatchEvent(new Event("resize"));
    flushSync();
  };
}

for (const width of [750, 640])
  it(`the_title_bar_gives_its_room_to_what_is_written: ${String(width)}`, async () => {
    await page.viewport(width, 338);
    const show = phone();
    const windows = windowsFixture();
    windows.open(filesFixture());
    const target = document.createElement("div");
    target.style.cssText = "position: fixed; inset: 0";
    document.body.append(target);
    const view = mount(CompactDesktop, {
      target,
      props: {
        windows,
        content: createRawSnippet(() => ({
          render: () => '<input aria-label="Text" style="display: block">',
        })),
      },
    });
    cleanup.push(() => unmount(view));
    flushSync();
    const field = page.getByRole("textbox", { name: "Text" }).element();
    const top = (): number => field.getBoundingClientRect().top;
    const before = top();
    (field as HTMLElement).focus();
    expect(before).toBeGreaterThan(30);

    show(50);
    expect(top()).toBeLessThan(2);
    expect(document.activeElement).toBe(field);

    show(338);
    expect(top()).toBe(before);

    // Somebody who looks closer has no keyboard open.
    show(169, 2);
    expect(top()).toBe(before);
  });
