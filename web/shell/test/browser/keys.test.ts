import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  SHORTCUTS,
  ShellKeys,
  type ShellKeysOptions,
} from "../../src/keys/keys.ts";
import ShortcutOverview from "../../src/keys/ShortcutOverview.svelte";
import { filesFixture, windowsFixture } from "../fixtures.ts";

const detach: (() => void)[] = [];
afterEach(() => {
  for (const off of detach.splice(0)) off();
  document.body.replaceChildren();
});

function setup(options: Partial<ShellKeysOptions> = {}) {
  const windows = windowsFixture();
  const files = filesFixture();
  const opened = [1, 2, 3].map(
    () => windows.open(files, { newWindow: true }) ?? "",
  );
  const calls = {
    launcher: vi.fn(),
    overview: vi.fn(),
    windowMenu: vi.fn(),
    region: vi.fn(),
  };
  const keys = new ShellKeys({
    windows,
    apple: false,
    dockApps: () => [files],
    ...calls,
    ...options,
  });
  detach.push(keys.attach(window));
  return { windows, keys, opened, calls };
}

type Init = KeyboardEventInit & { key: string };

/** Dispatches a keydown on `target` and returns whether something called `preventDefault`. */
function press(init: Init, target: EventTarget = document.body): boolean {
  const event = new KeyboardEvent("keydown", {
    bubbles: true,
    cancelable: true,
    composed: true,
    ...init,
  });
  target.dispatchEvent(event);
  return event.defaultPrevented;
}

const backtick: Init = { key: "`", code: "Backquote", altKey: true };
const focusedId = (w: ReturnType<typeof setup>["windows"]) =>
  w.focusedEntry()?.id;

describe("ShellKeys", () => {
  it("alt_backtick_cycles_mru", () => {
    const { windows, opened } = setup();
    const [first, second, third] = opened;
    expect(focusedId(windows)).toBe(third);

    press(backtick);
    expect(focusedId(windows)).toBe(second);
    press(backtick);
    expect(focusedId(windows)).toBe(first);

    // Releasing Alt ends the cycle; the next one starts from the new order.
    document.body.dispatchEvent(
      new KeyboardEvent("keyup", { key: "Alt", bubbles: true }),
    );
    press(backtick);
    expect(focusedId(windows)).toBe(second);
    press({ ...backtick, shiftKey: true });
    expect(focusedId(windows)).toBe(first);
  });

  it("cycle_skips_minimised_windows", () => {
    const { windows, opened } = setup();
    const [first, second, third] = opened;
    windows.minimise(third ?? "");
    press(backtick);
    expect(focusedId(windows)).toBe(first);
    expect(windows.desktop.windows.find((w) => w.id === third)?.minimised).toBe(
      true,
    );
    press(backtick);
    expect(focusedId(windows)).toBe(second);
    // A window minimised during the same Alt hold is skipped, not restored.
    windows.minimise(first ?? "");
    windows.focus(second ?? "");
    press({ ...backtick, shiftKey: true });
    expect(focusedId(windows)).toBe(second);
    expect(windows.desktop.windows.find((w) => w.id === first)?.minimised).toBe(
      true,
    );
  });

  it("focusing_another_window_ends_the_keyboard_move", () => {
    const { windows, opened } = setup();
    windows.startAdjust(opened[2] ?? "", "move");
    press(backtick);
    expect(windows.adjusting).toBeNull();
    // Enter belongs to the newly focused window again.
    expect(press({ key: "Enter" })).toBe(false);
  });

  it("shortcuts_ignored_in_text_field_except_mod_k_and_escape", () => {
    const { windows, opened, calls } = setup();
    const input = document.createElement("input");
    document.body.append(input);
    input.focus();

    expect(press(backtick, input)).toBe(false);
    expect(focusedId(windows)).toBe(opened[2]);
    expect(press({ key: "/", ctrlKey: true }, input)).toBe(false);
    expect(calls.overview).not.toHaveBeenCalled();

    // A text field in a module's shadow root counts too.
    const host = document.createElement("div");
    document.body.append(host);
    const inner = document.createElement("textarea");
    host.attachShadow({ mode: "open" }).append(inner);
    expect(press(backtick, inner)).toBe(false);
    expect(focusedId(windows)).toBe(opened[2]);

    expect(press({ key: "k", code: "KeyK", ctrlKey: true }, inner)).toBe(true);
    expect(calls.launcher).toHaveBeenCalledOnce();

    // During a keyboard move, a text field still gets its keys; typing ends the move.
    windows.startAdjust(opened[2] ?? "", "move");
    expect(press({ key: "ArrowLeft" }, input)).toBe(false);
    expect(windows.adjusting).toBeNull();
  });

  it("handles_shortcuts_before_module_code", () => {
    const { windows, opened } = setup();
    const host = document.createElement("div");
    document.body.append(host);
    const button = document.createElement("button");
    host.attachShadow({ mode: "open" }).append(button);
    const module = vi.fn();
    button.addEventListener("keydown", module);

    expect(
      press({ key: "W", code: "KeyW", altKey: true, shiftKey: true }, button),
    ).toBe(true);
    expect(module).not.toHaveBeenCalled();
    return vi.waitFor(() => {
      expect(windows.get(opened[2] ?? "")).toBeUndefined();
    });
  });

  it("window_menu_moves_10px_per_arrow", () => {
    const { windows, opened, calls } = setup();
    const id = opened[2] ?? "";
    const rect = () => windows.desktop.windows.find((w) => w.id === id)?.rect;
    const before = rect();

    expect(
      press({ key: " ", code: "Space", altKey: true, shiftKey: true }),
    ).toBe(true);
    expect(calls.windowMenu).toHaveBeenCalledWith(id);

    // The menu's Move item starts the keyboard move.
    windows.startAdjust(id, "move");
    for (let i = 0; i < 3; i++) press({ key: "ArrowRight" });
    press({ key: "ArrowDown", shiftKey: true });
    expect(press({ key: "Enter" })).toBe(true);
    expect(windows.adjusting).toBeNull();
    expect(rect()).toMatchObject({
      x: (before?.x ?? 0) + 30,
      y: (before?.y ?? 0) + 1,
      width: before?.width,
    });

    // Resize changes the size; Escape puts the window back.
    const moved = rect();
    windows.startAdjust(id, "resize");
    press({ key: "ArrowLeft" });
    expect(rect()?.width).toBe((moved?.width ?? 0) - 10);
    press({ key: "Escape" });
    expect(rect()).toEqual(moved);
  });

  it("cancel_after_the_area_shrank_keeps_the_window_inside", async () => {
    const { windows, opened } = setup();
    const id = opened[2] ?? "";
    windows.startAdjust(id, "move");
    const { setArea } = await import("../../src/wm/index.ts");
    windows.update((d) => setArea(d, { width: 500, height: 400 }));
    press({ key: "Escape" });
    const rect = windows.desktop.windows.find((w) => w.id === id)?.rect;
    expect(rect?.x).toBeLessThanOrEqual(500 - 64);
    expect(rect?.width).toBeLessThanOrEqual(500);
  });

  it("routes_window_and_shell_shortcuts", () => {
    const { windows, opened, calls } = setup();
    const id = opened[2] ?? "";
    const zone = () =>
      windows.desktop.windows.find((w) => w.id === id)?.snapped?.zone;
    const alt = { altKey: true, shiftKey: true };

    press({ key: "ArrowLeft", ...alt });
    expect(zone()).toBe("left");
    press({ key: "ArrowRight", ...alt });
    expect(zone()).toBe("right");
    press({ key: "ArrowUp", ...alt });
    expect(zone()).toBe("maximised");
    // Down restores, then minimises.
    press({ key: "ArrowDown", ...alt });
    expect(zone()).toBeUndefined();
    press({ key: "ArrowDown", ...alt });
    expect(focusedId(windows)).toBe(opened[1]);

    // Alt+1 focuses the first dock app's latest window, restoring it.
    press({ key: "1", code: "Digit1", altKey: true });
    expect(focusedId(windows)).toBe(id);

    expect(press({ key: "/", ctrlKey: true })).toBe(true);
    expect(calls.overview).toHaveBeenCalledOnce();
    expect(
      press({ key: "k", code: "KeyK", ctrlKey: true, metaKey: false }),
    ).toBe(true);
    expect(press({ key: "x", code: "KeyX", ctrlKey: true })).toBe(false);
  });

  it("uses_meta_as_mod_on_apple", () => {
    const { calls } = setup({ apple: true });
    expect(press({ key: "k", code: "KeyK", ctrlKey: true })).toBe(false);
    expect(press({ key: "k", code: "KeyK", metaKey: true })).toBe(true);
    expect(calls.launcher).toHaveBeenCalledOnce();
  });

  it("a_module_dialog_keeps_its_keys", () => {
    const { windows, opened, calls } = setup();
    const host = document.createElement("div");
    document.body.append(host);
    const dialog = document.createElement("dialog");
    const button = document.createElement("button");
    dialog.append(button);
    host.attachShadow({ mode: "open" }).append(dialog);
    dialog.show();
    windows.startAdjust(opened[2] ?? "", "move");

    expect(press({ key: "Escape" }, button)).toBe(false);
    expect(windows.adjusting).toBeNull();
    expect(
      press({ key: "W", code: "KeyW", altKey: true, shiftKey: true }, button),
    ).toBe(false);
    expect(windows.get(opened[2] ?? "")).toBeDefined();
    // Mod+K is still kept from the browser, without opening the launcher.
    expect(press({ key: "k", code: "KeyK", ctrlKey: true }, button)).toBe(true);
    expect(calls.launcher).not.toHaveBeenCalled();
  });

  it("ignores_shortcuts_while_a_modal_dialog_is_open", () => {
    const { windows, opened, calls } = setup();
    const dialog = document.createElement("dialog");
    dialog.setAttribute("open", "");
    document.body.append(dialog);
    expect(press(backtick)).toBe(false);
    expect(press({ key: "k", code: "KeyK", ctrlKey: true })).toBe(true);
    expect(focusedId(windows)).toBe(opened[2]);
    expect(calls.launcher).not.toHaveBeenCalled();
  });

  it("overview_lists_every_shortcut_with_platform_keys", async () => {
    const view = mount(ShortcutOverview, {
      target: document.body,
      props: { open: true, apple: true },
    });
    flushSync();
    const rows = document.querySelectorAll("dialog tbody tr");
    expect(rows).toHaveLength(SHORTCUTS.length);
    expect(rows[0]?.textContent).toContain("⌘K");
    expect(document.querySelector("dialog")?.textContent).toContain("⌥⇧W");
    await unmount(view);
  });
});
