import type { Attachment } from "svelte/attachments";
import { tabbable } from "./focus.ts";

/** A point of the window. */
export interface Point {
  readonly x: number;
  readonly y: number;
}

export interface ItemMenuOptions {
  /** Selects the items inside the element. */
  readonly items: string;
  /**
   * Opens the menu of `item` at `at`, usually by setting a `Menu`'s `at`. Answers false when there
   * is nothing to offer, which leaves the browser's own menu.
   */
  readonly ask: (item: Element, at: Point) => boolean;
}

/** How long a finger rests before it asks for the menu, and how far it may drift meanwhile. */
const HOLD_MS = 500;
const DRIFT = 10;
/** A click this soon after the release belongs to the long press. */
const RELEASE_MS = 400;

/** Inside an item, these keep the menu of the system. */
const SYSTEM =
  "a[href], textarea, select, [contenteditable='true'], " +
  "input:not([type=checkbox], [type=radio], [type=button], [type=submit])";

const rootOf = (node: Element): Document | ShadowRoot =>
  node.getRootNode() as Document | ShadowRoot;

/** Chromium keeps a shadow root's selection on the root; elsewhere the document knows it. */
function selectedAt(node: Element): boolean {
  const root = rootOf(node) as { getSelection?: () => Selection | null };
  const selection = root.getSelection?.() ?? document.getSelection();
  return (
    !!selection && !selection.isCollapsed && selection.containsNode(node, true)
  );
}

/** Where a menu asked for by key opens: just inside the item. */
function inside(item: Element): Point {
  const box = item.getBoundingClientRect();
  return {
    x: box.left + Math.min(box.width / 4, 64),
    y: box.top + box.height / 4,
  };
}

/**
 * An attachment that asks for the menu of an item: by a right click or a long press on it, and by
 * the menu key or Shift+F10 on the one that has the focus or is a listbox's active descendant. The
 * item takes the focus first, so that `Menu` can give it back.
 */
export function itemMenu({
  items,
  ask,
}: ItemMenuOptions): Attachment<HTMLElement> {
  return (node) => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let release: ReturnType<typeof setTimeout> | undefined;
    let from: Point = { x: 0, y: 0 };
    /** The press has asked: its release is no click, and the browser's own long press says nothing new. */
    let held = false;
    /** The item under the finger. */
    let touched: HTMLElement | undefined;
    /** Read before the press: a right click on a Mac selects the word it lands on. */
    let onSelection = false;

    const itemOf = (target: Element): Element | null => {
      const item = target.closest(items);
      if (!item || !node.contains(item)) return null;
      const own = target.closest(SYSTEM);
      return own && own !== item && item.contains(own) ? null : item;
    };
    const open = (item: Element, at: Point): boolean => {
      if (!item.contains(rootOf(item).activeElement)) {
        const first =
          item instanceof HTMLElement && item.tabIndex >= 0
            ? item
            : tabbable(item)[0];
        first?.focus({ preventScroll: true });
      }
      return ask(item, at);
    };
    /** A phone also selects text, and shows its own sheet for a picture, where a finger rests. */
    const quiet = (item?: Element): void => {
      for (const name of [
        "user-select",
        "-webkit-user-select",
        "-webkit-touch-callout",
      ]) {
        touched?.style.removeProperty(name);
        if (item instanceof HTMLElement) item.style.setProperty(name, "none");
      }
      touched = item instanceof HTMLElement ? item : undefined;
    };
    const stop = (): void => {
      clearTimeout(timer);
      timer = undefined;
    };

    const down = (event: PointerEvent): void => {
      stop();
      clearTimeout(release);
      held = false;
      const target = event.target as Element;
      onSelection = selectedAt(target);
      const item = itemOf(target);
      if (event.pointerType !== "touch" || !item || onSelection) return;
      from = { x: event.clientX, y: event.clientY };
      quiet(item);
      timer = setTimeout(() => {
        timer = undefined;
        held = open(item, from);
      }, HOLD_MS);
    };
    const move = (event: PointerEvent): void => {
      if (Math.hypot(event.clientX - from.x, event.clientY - from.y) > DRIFT)
        stop();
    };
    const up = (): void => {
      stop();
      quiet();
      release = setTimeout(() => {
        held = false;
      }, RELEASE_MS);
    };
    const menu = (event: MouseEvent): void => {
      const byTouch = timer !== undefined;
      stop();
      if (held) {
        event.preventDefault();
        return;
      }
      const item = onSelection ? null : itemOf(event.target as Element);
      if (!item || !open(item, { x: event.clientX, y: event.clientY })) return;
      held = byTouch;
      event.preventDefault();
    };
    const click = (event: Event): void => {
      if (!held) return;
      held = false;
      event.stopPropagation();
      event.preventDefault();
    };
    const key = (event: KeyboardEvent): void => {
      if (
        event.key !== "ContextMenu" &&
        !(event.key === "F10" && event.shiftKey)
      )
        return;
      const target = event.target as Element;
      const active = target.getAttribute("aria-activedescendant");
      const item = itemOf(
        (active === null ? null : rootOf(target).getElementById(active)) ??
          target,
      );
      if (item && open(item, inside(item))) event.preventDefault();
    };

    node.addEventListener("pointerdown", down);
    node.addEventListener("pointermove", move);
    node.addEventListener("pointerup", up);
    node.addEventListener("pointercancel", up);
    node.addEventListener("contextmenu", menu);
    node.addEventListener("click", click, true);
    node.addEventListener("keydown", key);
    return (): void => {
      stop();
      quiet();
      clearTimeout(release);
      node.removeEventListener("pointerdown", down);
      node.removeEventListener("pointermove", move);
      node.removeEventListener("pointerup", up);
      node.removeEventListener("pointercancel", up);
      node.removeEventListener("contextmenu", menu);
      node.removeEventListener("click", click, true);
      node.removeEventListener("keydown", key);
    };
  };
}
