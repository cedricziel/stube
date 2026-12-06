import { createRawSnippet, flushSync, mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { userEvent } from "vitest/browser";
import type { Windows } from "../../src/context/windows.ts";
import Desktop from "../../src/desktop/Desktop.svelte";
import { ShellKeys } from "../../src/keys/keys.ts";
import { cycleRegion } from "../../src/keys/regions.ts";
import { filesFixture, windowsFixture } from "../fixtures.ts";

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

/** A desktop with `count` Files windows, a stand-in dock after it and the shell's keys. */
function showDesktop(count: number): { windows: Windows; ids: string[] } {
  const windows = windowsFixture();
  const files = filesFixture();
  const ids = Array.from(
    { length: count },
    () => windows.open(files, { newWindow: true }) ?? "",
  );
  const target = document.createElement("div");
  target.style.cssText = "position: fixed; inset: 0 0 64px 0";
  const dock = document.createElement("nav");
  dock.setAttribute("aria-label", "Dock");
  dock.innerHTML =
    '<div role="toolbar"><button tabindex="0">Files</button></div>';
  document.body.append(target, dock);
  const view = mount(Desktop, {
    target,
    props: {
      windows,
      content: createRawSnippet(() => ({
        render: () => "<div><button>First</button><button>Last</button></div>",
      })),
    },
  });
  const keys = new ShellKeys({
    windows,
    apple: false,
    dockApps: () => [files],
    launcher: () => undefined,
    overview: () => undefined,
    windowMenu: () => undefined,
    region: (step) => {
      cycleRegion(step, windows.focusedEntry()?.id);
    },
  });
  cleanup.push(() => unmount(view), keys.attach(window));
  flushSync();
  return { windows, ids };
}

const frame = (id: string): HTMLElement => {
  const el = document.querySelector<HTMLElement>(`[data-window="${id}"]`);
  if (!el) throw new Error(`no window ${id}`);
  return el;
};
const button = (id: string, name: string): HTMLElement => {
  const el = [...frame(id).querySelectorAll<HTMLElement>("button")].find(
    (b) => b.textContent === name,
  );
  if (!el) throw new Error(`no ${name} button`);
  return el;
};
const dockItem = (): HTMLElement | null => document.querySelector("nav button");
const status = (): string =>
  document.querySelector(".desktop > [role=status]")?.textContent ?? "";
const settle = async (): Promise<void> => {
  flushSync();
  await tick();
  await Promise.resolve();
};

describe("desktop accessibility", () => {
  it("f6_cycles_regions", async () => {
    const { ids } = showDesktop(1);
    const id = ids[0] ?? "";
    button(id, "Last").focus();

    await userEvent.keyboard("{F6}");
    expect(document.activeElement).toBe(dockItem());
    await userEvent.keyboard("{F6}");
    expect(document.activeElement, "back where the window had focus").toBe(
      button(id, "Last"),
    );
    await userEvent.keyboard("{Shift>}{F6}{/Shift}");
    expect(document.activeElement).toBe(dockItem());
  });

  it("tab_leaves_window_at_last_control", async () => {
    const { ids } = showDesktop(1);
    button(ids[0] ?? "", "Last").focus();
    await userEvent.tab();
    expect(frame(ids[0] ?? "").contains(document.activeElement)).toBe(false);
  });

  it("closing_last_window_focuses_dock", async () => {
    const { windows, ids } = showDesktop(2);
    const [first, second] = ids;
    button(second ?? "", "First").focus();
    await windows.close(second ?? "");
    await settle();
    expect(frame(first ?? "").contains(document.activeElement)).toBe(true);

    await userEvent.keyboard("{Alt>}{Shift>}W{/Shift}{/Alt}");
    await settle();
    expect(windows.entries()).toHaveLength(0);
    expect(document.activeElement).toBe(dockItem());
  });

  it("focusing_from_the_dock_moves_focus_into_the_window", async () => {
    const { windows, ids } = showDesktop(2);
    const [first] = ids;
    button(first ?? "", "Last").focus();
    dockItem()?.focus();
    windows.focus(first ?? "");
    await settle();
    expect(document.activeElement).toBe(button(first ?? "", "Last"));
  });

  it("announces_window_open", async () => {
    const { windows } = showDesktop(1);
    windows.open(filesFixture(), { newWindow: true });
    await settle();
    expect(status()).toBe("Files window opened");
    windows.minimise(windows.focusedEntry()?.id ?? "");
    await settle();
    expect(status()).toBe("Files minimised");
  });

  it("minimised_window_is_inert", async () => {
    const { windows, ids } = showDesktop(1);
    const id = ids[0] ?? "";
    windows.minimise(id);
    await settle();
    expect(frame(id).inert).toBe(true);
    button(id, "First").focus();
    expect(document.activeElement).not.toBe(button(id, "First"));
  });
});
