/**
 * Keyboard focus between the shell's regions (design D14): the dock and the focused window, later
 * also the mini-player and an open tray. `F6` moves through them; closing a window moves focus to
 * the next window or the dock.
 */

/** The element that last had focus inside each window, also inside a module's shadow root. */
const lastFocus = new WeakMap<Element, Element>();

/** Records `event`'s real target as the place to return to in `frame`. */
export function remember(frame: Element, event: FocusEvent): void {
  const target = event.composedPath()[0];
  if (target instanceof Element) lastFocus.set(frame, target);
}

const frameOf = (id: string): HTMLElement | null =>
  document.querySelector<HTMLElement>(`[data-window="${CSS.escape(id)}"]`);

const dock = (): HTMLElement | null =>
  document.querySelector<HTMLElement>('nav[aria-label="Dock"]');

/** Focuses the dock's current item; false when there is no dock. */
export function focusDock(): boolean {
  const item = dock()?.querySelector<HTMLElement>('[tabindex="0"]');
  item?.focus();
  return item !== undefined && item !== null;
}

/** Focuses where window `id` last had focus, else the window itself. */
export function focusWindow(id: string): boolean {
  const frame = frameOf(id);
  if (!frame) return false;
  const last = lastFocus.get(frame);
  if (
    last instanceof HTMLElement &&
    last.isConnected &&
    frame.contains(hostOf(last))
  )
    last.focus();
  else frame.focus();
  return true;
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
