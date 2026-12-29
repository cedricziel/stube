import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { userEvent } from "vitest/browser";
import type { ManifestModule } from "../../src/boot/types.ts";
import type { Windows } from "../../src/context/windows.ts";
import Dock from "../../src/dock/Dock.svelte";
import { filesFixture, windowsFixture } from "../fixtures.ts";

const files = filesFixture();
const notes: ManifestModule = {
  ...files,
  id: "notes",
  surface: { ...files.surface, nav: { name: "Notes", icon: "files" } },
  bundle: files.bundle && {
    ...files.bundle,
    windows: { ...files.bundle.windows, multi: false },
  },
};

const views: ReturnType<typeof mount>[] = [];
afterEach(async () => {
  for (const view of views.splice(0)) await unmount(view);
  document.body.replaceChildren();
});

function showDock(): Windows {
  const windows = windowsFixture();
  views.push(
    mount(Dock, {
      target: document.body,
      props: {
        windows,
        modules: [files, notes],
        pinned: ["files", "notes"],
        apple: false,
      },
    }),
  );
  flushSync();
  return windows;
}

const item = (name: string): HTMLButtonElement => {
  const button = [
    ...document.querySelectorAll<HTMLButtonElement>("nav button"),
  ].find((b) => b.getAttribute("aria-label")?.startsWith(name));
  if (!button) throw new Error(`no dock item ${name}`);
  return button;
};

const click = (el: Element, init: MouseEventInit = {}) => {
  el.dispatchEvent(
    new MouseEvent(init.button === 1 ? "auxclick" : "click", {
      bubbles: true,
      cancelable: true,
      ...init,
    }),
  );
  flushSync();
};

describe("dock", () => {
  it("click_opens_then_focuses", () => {
    const windows = showDock();
    click(item("Files"));
    expect(windows.entries()).toHaveLength(1);
    const [first] = windows.entries();
    windows.minimise(first?.id ?? "");
    click(item("Files"));
    expect(windows.entries()).toHaveLength(1);
    expect(windows.focusedEntry()?.id).toBe(first?.id);
  });

  it("mod_click_opens_second_window", () => {
    const windows = showDock();
    click(item("Files"));
    click(item("Files"), { ctrlKey: true });
    expect(windows.entries()).toHaveLength(2);
    click(item("Files"), { button: 1 });
    expect(windows.entries()).toHaveLength(3);
  });

  it("mod_click_focuses_single_window_app", () => {
    const windows = showDock();
    click(item("Notes"));
    click(item("Notes"), { ctrlKey: true });
    expect(windows.entries()).toHaveLength(1);
  });

  it("several_windows_list_on_click", () => {
    const windows = showDock();
    const a = windows.open(files) ?? "";
    const b = windows.open(files, { newWindow: true }) ?? "";
    windows.setTitle(a, "Holiday");
    windows.setTitle(b, "Invoices");
    flushSync();
    click(item("Files"));
    const menu = document.querySelector("[role=menu]:popover-open");
    const entries = [...(menu?.querySelectorAll("[role=menuitem]") ?? [])];
    expect(entries.map((e) => e.textContent.trim())).toEqual([
      "Invoices",
      "Holiday",
    ]);
    const holiday = entries[1];
    if (!holiday) throw new Error("no second entry");
    click(holiday);
    expect(windows.focusedEntry()?.id).toBe(a);
    expect(windows.entries()).toHaveLength(2);
  });

  it("second_click_closes_the_window_list_and_escape_returns_focus", async () => {
    const windows = showDock();
    windows.open(files);
    windows.open(files, { newWindow: true });
    flushSync();
    const button = item("Files");
    expect(button.getAttribute("aria-haspopup")).toBe("menu");
    await userEvent.click(button);
    const menu = document.querySelector("[role=menu]");
    expect(menu?.matches(":popover-open")).toBe(true);
    expect(button.getAttribute("aria-expanded")).toBe("true");
    await userEvent.click(button);
    expect(menu?.matches(":popover-open")).toBe(false);
    await userEvent.click(button);
    await userEvent.keyboard("{Escape}");
    expect(menu?.matches(":popover-open")).toBe(false);
    expect(document.activeElement).toBe(button);
  });

  it("marks_the_focused_app_active", () => {
    const windows = showDock();
    windows.open(files);
    windows.open(notes);
    flushSync();
    const active = () =>
      [...document.querySelectorAll(".item.active button")].map((b) =>
        b.getAttribute("aria-label"),
      );
    expect(active()).toEqual(["Notes, 1 window"]);
  });

  it("shows_badge_and_running_state_in_the_label", () => {
    const windows = showDock();
    const id = windows.open(files) ?? "";
    windows.setBadge(id, 3);
    flushSync();
    expect(item("Files").getAttribute("aria-label")).toBe(
      "Files, 1 window, badge 3",
    );
    expect(item("Notes").getAttribute("aria-label")).toBe("Notes");
  });
});
