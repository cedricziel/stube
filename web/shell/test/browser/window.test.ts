import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { ManifestModule } from "../../src/boot/types.ts";
import { Toasts } from "../../src/context/toasts.ts";
import { Windows } from "../../src/context/windows.ts";
import { places } from "../../src/desktop/places.ts";
import Desktop from "../../src/desktop/Desktop.svelte";
import * as wm from "../../src/wm/index.ts";

const AREA = { width: 1200, height: 800 };

const notes: ManifestModule = {
  id: "notes",
  version: "0.1.0",
  authorized: true,
  surface: {
    nav: { name: "Notes", icon: "files" },
    routes: [],
    open_with: [],
    share_targets: [],
  },
  bundle: {
    entry: "",
    css: [],
    contract: "^1",
    runtime: "bundled",
    windows: { multi: false, default_size: [600, 400], min_size: [360, 280] },
    backgrounds: [],
    accepts: [],
  },
  content_reads: [],
};

const views: ReturnType<typeof mount>[] = [];
afterEach(async () => {
  for (const view of views.splice(0)) await unmount(view);
  document.body.replaceChildren();
});

function showDesktop(
  options: Partial<ConstructorParameters<typeof Windows>[0]> = {},
): { windows: Windows; id: string } {
  let n = 0;
  const windows = new Windows({
    area: AREA,
    newId: () => `w_${String(++n)}`,
    toasts: new Toasts(),
    ...options,
  });
  const id = windows.open(notes) ?? "";
  const target = document.createElement("div");
  target.style.cssText = `position: fixed; inset: 0; width: ${String(AREA.width)}px; height: ${String(AREA.height)}px`;
  document.body.append(target);
  views.push(
    mount(Desktop, {
      target,
      props: {
        windows,
        content: createRawSnippet(() => ({
          render: () => "<p>Content</p>",
        })),
      },
    }),
  );
  flushSync();
  return { windows, id };
}

const frame = (): HTMLElement => {
  const el = document.querySelector<HTMLElement>("section[aria-labelledby]");
  if (!el) throw new Error("no window frame");
  return el;
};

const box = (el: HTMLElement) => {
  const { x, y, width, height } = el.getBoundingClientRect();
  return { x, y, width, height };
};

function pointer(
  el: Element,
  type: "pointerdown" | "pointermove" | "pointerup" | "lostpointercapture",
  x: number,
  y: number,
): void {
  el.dispatchEvent(
    new PointerEvent(type, {
      bubbles: true,
      cancelable: true,
      composed: true,
      pointerId: 1,
      pointerType: "mouse",
      isPrimary: true,
      button: 0,
      buttons: type === "pointerup" ? 0 : 1,
      clientX: x,
      clientY: y,
    }),
  );
  flushSync();
}

describe("window frame", () => {
  it("title_bar_double_click_toggles_maximise", () => {
    showDesktop();
    const before = box(frame());
    expect(before).toEqual({ x: 32, y: 32, width: 600, height: 400 });

    const title = frame().querySelector("header");
    title?.dispatchEvent(
      new MouseEvent("dblclick", { bubbles: true, detail: 2 }),
    );
    flushSync();
    expect(box(frame())).toEqual({ x: 0, y: 0, ...AREA });
    expect(
      frame().querySelector("[aria-label='Restore']"),
      "maximise control turns into restore",
    ).not.toBeNull();

    title?.dispatchEvent(
      new MouseEvent("dblclick", { bubbles: true, detail: 2 }),
    );
    flushSync();
    expect(box(frame())).toEqual(before);
  });

  it("corner_drag_resizes", () => {
    const { windows, id } = showDesktop();
    const grip = frame().querySelector('[data-edge="se"]');
    if (!grip) throw new Error("no corner grip");
    pointer(grip, "pointerdown", 632, 432);
    pointer(grip, "pointermove", 732, 482);
    pointer(grip, "pointermove", 100, 100);
    // Stops at the app's minimum size.
    expect(box(frame())).toEqual({ x: 32, y: 32, width: 360, height: 280 });
    pointer(grip, "pointermove", 732, 482);
    pointer(grip, "pointerup", 732, 482);
    expect(box(frame())).toEqual({ x: 32, y: 32, width: 700, height: 450 });
    // Moving after release changes nothing.
    pointer(grip, "pointermove", 900, 700);
    expect(windows.desktop.windows.find((w) => w.id === id)?.rect).toEqual({
      x: 32,
      y: 32,
      width: 700,
      height: 450,
    });
  });

  it("a_dragged_size_and_position_come_back_in_a_new_tab", () => {
    const items = new Map<string, string>();
    const kept = places(
      {
        getItem: (key) => items.get(key) ?? null,
        setItem: (key, value) => void items.set(key, value),
      },
      "account-a",
    );
    showDesktop({ places: kept });
    const grip = frame().querySelector('[data-edge="se"]');
    const title = frame().querySelector("header");
    if (!grip || !title) throw new Error("no window parts");

    pointer(grip, "pointerdown", 632, 432);
    pointer(grip, "pointermove", 732, 482);
    pointer(grip, "pointerup", 732, 482);
    expect(kept.get("notes")).toEqual({
      x: 32,
      y: 32,
      width: 700,
      height: 450,
    });

    pointer(title, "pointerdown", 300, 50);
    pointer(title, "pointermove", 340, 90);
    pointer(title, "pointerup", 340, 90);
    expect(kept.get("notes")).toEqual({
      x: 72,
      y: 72,
      width: 700,
      height: 450,
    });
  });

  it("click_without_moving_leaves_a_snapped_window", () => {
    const { windows, id } = showDesktop();
    windows.update((d) => wm.snap(d, id, "left"));
    flushSync();
    const title = frame().querySelector("header");
    if (!title) throw new Error("no title bar");
    // Inside the top snap zone, with a jitter below the drag threshold.
    pointer(title, "pointerdown", 300, 4);
    pointer(title, "pointermove", 301, 5);
    pointer(title, "pointerup", 301, 5);
    expect(box(frame())).toEqual({ x: 0, y: 0, width: 600, height: 800 });
  });

  it("keyboard_focus_raises_a_background_window", () => {
    const { windows, id } = showDesktop();
    windows.open({ ...notes, id: "other" }, {});
    flushSync();
    expect(windows.focusedEntry()?.id).not.toBe(id);
    frame().querySelector<HTMLElement>("[aria-label='Minimise']")?.focus();
    flushSync();
    expect(windows.focusedEntry()?.id).toBe(id);
  });

  it("lost_capture_ends_the_drag", () => {
    showDesktop();
    const title = frame().querySelector("header");
    if (!title) throw new Error("no title bar");
    pointer(title, "pointerdown", 300, 50);
    pointer(title, "pointermove", 4, 300);
    pointer(title, "lostpointercapture", 4, 300);
    expect(document.querySelector(".snap-preview")).toBeNull();
    const after = box(frame());
    pointer(title, "pointermove", 600, 600);
    expect(box(frame())).toEqual(after);
  });

  it("pressing_inside_the_open_window_menu_does_not_drag", () => {
    showDesktop();
    const title = frame().querySelector("header");
    const menu = frame().querySelector("[role=menu]");
    if (!title || !menu) throw new Error("no window menu");
    pointer(menu, "pointerdown", 300, 50);
    pointer(title, "pointermove", 700, 300);
    expect(box(frame())).toMatchObject({ x: 32, y: 32 });
  });

  it("window_menu_move_shows_the_keyboard_hint", () => {
    const { windows } = showDesktop();
    const item = [
      ...frame().querySelectorAll<HTMLElement>("[role=menuitem]"),
    ].find((el) => el.textContent.trim() === "Move");
    item?.click();
    flushSync();
    expect(frame().querySelector("[role=status]")?.textContent).toContain(
      "Move with the arrow keys",
    );

    windows.adjustBy({ x: 10, y: 0 });
    windows.endAdjust(true);
    flushSync();
    expect(box(frame()).x).toBe(42);
    expect(frame().querySelector("[role=status]")?.textContent).toBe("");
  });

  it("edge_drag_keeps_the_grab_offset", () => {
    showDesktop();
    const edge = frame().querySelector('[data-edge="e"]');
    if (!edge) throw new Error("no edge");
    // The right edge is at x = 632; press 3 px outside it.
    pointer(edge, "pointerdown", 635, 200);
    pointer(edge, "pointermove", 645, 200);
    expect(box(frame()).width).toBe(610);
  });

  it("dragging_the_title_bar_previews_and_snaps", () => {
    showDesktop();
    const title = frame().querySelector("header");
    if (!title) throw new Error("no title bar");
    pointer(title, "pointerdown", 300, 50);
    pointer(title, "pointermove", 4, 300);
    const preview = document.querySelector<HTMLElement>(".snap-preview");
    expect(preview && box(preview)).toEqual({
      x: 0,
      y: 0,
      width: 600,
      height: 800,
    });
    pointer(title, "pointerup", 4, 300);
    expect(document.querySelector(".snap-preview")).toBeNull();
    expect(box(frame())).toEqual({ x: 0, y: 0, width: 600, height: 800 });
  });

  it("controls_minimise_and_close", async () => {
    const { windows, id } = showDesktop();
    frame().querySelector<HTMLElement>("[aria-label='Minimise']")?.click();
    flushSync();
    expect(frame().hidden).toBe(true);
    expect(frame().inert).toBe(true);
    windows.focus(id);
    flushSync();
    frame().querySelector<HTMLElement>("[aria-label='Close']")?.click();
    await expect
      .poll(() => document.querySelector("section[aria-labelledby]"))
      .toBeNull();
  });

  it("turned_off_window_closes_on_press", async () => {
    const { windows, id } = showDesktop();
    windows.turnOff("notes");
    flushSync();
    frame().dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    await expect.poll(() => windows.get(id)).toBeUndefined();
  });
});

describe("unfinished input in a window", () => {
  const body = (): HTMLElement => {
    const host = document.createElement("div");
    frame().querySelector(".body")?.append(host);
    const root = host.attachShadow({ mode: "open" });
    root.innerHTML = `<input aria-label="Task"><input type="search" aria-label="Find"><dialog></dialog><search><input aria-label="People"></search><div role="search"><input aria-label="Rows"></div>`;
    return host;
  };
  const type = (el: HTMLInputElement, value: string): void => {
    el.value = value;
    el.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
  };

  it("is what the person typed and has not cleared, or an open dialog", () => {
    const { windows, id } = showDesktop();
    const root = body().shadowRoot;
    const [task, find, people, rows] = root?.querySelectorAll("input") ?? [];
    const dialog = root?.querySelector("dialog");
    if (!task || !find || !people || !rows || !dialog)
      throw new Error("no fields");
    expect(windows.holdsInput(id)).toBe(false);
    type(find, "cat");
    expect(windows.holdsInput(id)).toBe(false);
    // A field in a search landmark is a search, whatever its type.
    type(people, "Sam");
    type(rows, "milk");
    expect(windows.holdsInput(id)).toBe(false);
    type(task, "Milk");
    expect(windows.holdsInput(id)).toBe(true);
    type(task, "");
    expect(windows.holdsInput(id)).toBe(false);
    dialog.show();
    expect(windows.holdsInput(id)).toBe(true);
    dialog.close();
    expect(windows.holdsInput(id)).toBe(false);
  });
});
