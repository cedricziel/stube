import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { ManifestModule } from "../../src/boot/types.ts";
import { Toasts } from "../../src/context/toasts.ts";
import { Windows } from "../../src/context/windows.ts";
import Desktop from "../../src/desktop/Desktop.svelte";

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

function showDesktop(): { windows: Windows; id: string } {
  const windows = new Windows({
    area: AREA,
    newId: () => "w_1",
    toasts: new Toasts(),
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
  type: "pointerdown" | "pointermove" | "pointerup",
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
});
