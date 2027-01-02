/**
 * Keyboard focus between the shell's regions (design D14): the dock and the focused window, later
 * also the mini-player and an open tray. `F6` moves through them; closing a window moves focus to
 * the next window or the dock.
 */
import { focusedElement } from "@stube/ui";

/** The element that last had focus inside each window, also inside a module's shadow root. */
const lastFocus = new WeakMap<Element, Element>();

/** Records `event`'s real target as the place to return to in `frame`. */
export function remember(frame: Element, event: FocusEvent): void {
  const target = event.composedPath()[0];
  // A click on plain content focuses the frame; keep the control the person last used.
  if (target instanceof Element && target !== frame)
    lastFocus.set(frame, target);
}

let moving = false;

/** Whether the shell, not the person, is moving focus right now. */
export const movingFocus = (): boolean => moving;

/** Focuses `el` as the shell; true when focus landed on it. */
function moveFocus(el: HTMLElement): boolean {
  moving = true;
  try {
    el.focus({ preventScroll: true });
  } finally {
    moving = false;
  }
  return focusedElement() === el;
}

const frameOf = (id: string): HTMLElement | null =>
  document.querySelector<HTMLElement>(`[data-window="${CSS.escape(id)}"]`);

const dock = (): HTMLElement | null =>
  document.querySelector<HTMLElement>("nav[data-dock]");

/** Focuses the dock's current item; false when focus did not land there. */
export function focusDock(): boolean {
  const item = dock()?.querySelector<HTMLElement>('[tabindex="0"]');
  return item ? moveFocus(item) : false;
}

/** The first control in the dock after `el`, which may stand in the dock or before it. */
export const dockControlAfter = (el: Element): HTMLElement | undefined =>
  [...(dock()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find(
    (button) =>
      !el.contains(button) &&
      el.compareDocumentPosition(button) & Node.DOCUMENT_POSITION_FOLLOWING &&
      !button.disabled &&
      button.checkVisibility(),
  );

/** Focuses where window `id` last had focus, else the window itself; false when neither took it. */
export function focusWindow(id: string): boolean {
  const frame = frameOf(id);
  if (!frame) return false;
  const last = lastFocus.get(frame);
  if (
    last instanceof HTMLElement &&
    last.isConnected &&
    frame.contains(hostOf(last)) &&
    moveFocus(last)
  )
    return true;
  return moveFocus(frame);
}

/** The element in the document that contains `el`, crossing shadow roots. */
function hostOf(el: Element): Element {
  let node: Element = el;
  for (;;) {
    const root = node.getRootNode();
    if (!(root instanceof ShadowRoot)) return node;
    node = root.host;
  }
}

/** Moves focus to the next (`1`) or previous (`-1`) region; `focused` is the focused window. */
export function cycleRegion(step: 1 | -1, focused: string | undefined): void {
  const regions: { el: HTMLElement | null; focus: () => boolean }[] = [
    { el: dock(), focus: focusDock },
  ];
  if (focused)
    regions.push({ el: frameOf(focused), focus: () => focusWindow(focused) });
  const present = regions.filter((r) => r.el);
  if (!present.length) return;
  const active = document.activeElement;
  const current = present.findIndex((r) => active && r.el?.contains(active));
  const start = current === -1 ? (step === 1 ? -1 : 0) : current;
  for (let n = 1; n <= present.length; n++) {
    const region =
      present[(start + n * step + n * present.length) % present.length];
    if (region?.focus()) return;
  }
}
