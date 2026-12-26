import type { MenuItem } from "@stube/ui";

/** What can be done with one item here; an action that is left out is not offered. */
export interface ItemActions {
  readonly open: () => void;
  readonly cover?: (() => void) | undefined;
  readonly add?: (() => void) | undefined;
  readonly favourite?: (() => void) | undefined;
  readonly remove?: (() => void) | undefined;
}

export function itemMenu(favourite: boolean, actions: ItemActions): MenuItem[] {
  const { open, cover, add, favourite: mark, remove } = actions;
  return [
    { id: "open", label: "Open", hint: "Enter", onselect: open },
    ...(cover ? [{ id: "cover", label: "Set as album cover", onselect: cover }] : []),
    ...(add ? [{ id: "add", label: "Add to album…", onselect: add }] : []),
    ...(mark
      ? [{ id: "favourite", label: favourite ? "Unfavourite" : "Favourite", hint: "F", onselect: mark }]
      : []),
    ...(remove ? [{ id: "remove", label: "Remove from album", danger: true, onselect: remove }] : []),
  ];
}

export interface Point {
  readonly x: number;
  readonly y: number;
}

/** How long a finger rests before it asks for the menu, and how far it may drift meanwhile. */
const HOLD_MS = 500;
const DRIFT = 10;

/**
 * Asks for a tile's menu by a right click or a long press on it. `ask` answers false to leave the
 * browser's own menu; the keys that ask for a menu are the grid's to handle.
 */
export function askable(node: HTMLElement, ask: (tile: Element, at: Point) => boolean) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let from: Point = { x: 0, y: 0 };
  /** The press has asked: its release is no click, and the browser's own long press says nothing new. */
  let held = false;
  const tileOf = (event: Event): Element | null =>
    (event.target as Element).closest("[role=option]");
  const stop = (): void => {
    clearTimeout(timer);
    timer = undefined;
  };
  const down = (event: PointerEvent): void => {
    stop();
    held = false;
    const tile = tileOf(event);
    if (event.pointerType !== "touch" || !tile) return;
    from = { x: event.clientX, y: event.clientY };
    timer = setTimeout(() => {
      held = ask(tile, from);
    }, HOLD_MS);
  };
  const move = (event: PointerEvent): void => {
    if (Math.hypot(event.clientX - from.x, event.clientY - from.y) > DRIFT) stop();
  };
  const menu = (event: MouseEvent): void => {
    stop();
    const tile = tileOf(event);
    if (held) event.preventDefault();
    else if (tile && ask(tile, { x: event.clientX, y: event.clientY })) event.preventDefault();
  };
  const click = (event: Event): void => {
    if (!held) return;
    held = false;
    event.stopPropagation();
    event.preventDefault();
  };
  node.addEventListener("pointerdown", down);
  node.addEventListener("pointermove", move);
  node.addEventListener("pointerup", stop);
  node.addEventListener("pointercancel", stop);
  node.addEventListener("contextmenu", menu);
  node.addEventListener("click", click, true);
  return {
    destroy(): void {
      stop();
      node.removeEventListener("pointerdown", down);
      node.removeEventListener("pointermove", move);
      node.removeEventListener("pointerup", stop);
      node.removeEventListener("pointercancel", stop);
      node.removeEventListener("contextmenu", menu);
      node.removeEventListener("click", click, true);
    },
  };
}

export const asksForMenu = (event: KeyboardEvent): boolean =>
  event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey);

export const asksToFavourite = (event: KeyboardEvent): boolean =>
  event.key.toLowerCase() === "f" && !event.ctrlKey && !event.metaKey && !event.altKey;

/** Where a menu asked for by key opens: just inside the tile. */
export function besideTile(tile: Element): Point {
  const box = tile.getBoundingClientRect();
  return { x: box.left + box.width / 4, y: box.top + box.height / 4 };
}
