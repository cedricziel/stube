const FOCUSABLE = [
  "a[href]",
  "button:not(:disabled)",
  "input:not(:disabled)",
  "select:not(:disabled)",
  "textarea:not(:disabled)",
  "[tabindex]:not([tabindex='-1'])",
  "[contenteditable='true']",
].join(",");

/** The elements inside `root` that Tab reaches, in document order. */
export function tabbable(root: Element): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
    (el) =>
      // Browsers say -1 for editable text, although Tab reaches it.
      (el.tabIndex >= 0 || !el.hasAttribute("tabindex")) &&
      el.getClientRects().length > 0,
  );
}

/**
 * The element with the focus, or the body when nothing has it. An app is in a shadow root, and
 * `document.activeElement` names only the element around that.
 */
export function focusedElement(): Element | null {
  let active = document.activeElement;
  while (active?.shadowRoot?.activeElement)
    active = active.shadowRoot.activeElement;
  return active;
}

let moved = false;

/** Runs `move`, which puts the focus somewhere that nobody went to, as a dialog that opens does. */
export function moveFocus(move: () => void): void {
  moved = true;
  try {
    move();
  } finally {
    moved = false;
  }
}

/** As {@link moveFocus}, for a move the browser makes right after the event that is handled now. */
export function focusMovesNext(): void {
  moved = true;
  setTimeout(() => (moved = false));
}

/** True inside {@link moveFocus}, so also in the focus events it causes. */
export const focusIsMoved = (): boolean => moved;

/** Keeps Tab and Shift+Tab inside `root`, wrapping at either end. */
export function trapTab(root: Element, event: KeyboardEvent): void {
  if (event.key !== "Tab") return;
  const items = tabbable(root);
  const first = items[0];
  const last = items[items.length - 1];
  if (!first || !last) {
    event.preventDefault();
    return;
  }
  const active = focusedElement();
  if (event.shiftKey && (active === first || !root.contains(active))) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && (active === last || !root.contains(active))) {
    event.preventDefault();
    first.focus();
  }
}

/**
 * The index an arrow, Home or End key moves to from `at` among `count` items, or undefined for
 * other keys. `wrap` cycles past the ends; otherwise movement stops there.
 */
export function navTarget(
  key: string,
  at: number,
  count: number,
  {
    orientation,
    wrap,
  }: { orientation: "horizontal" | "vertical"; wrap: boolean },
): number | undefined {
  if (count === 0) return undefined;
  const [back, forward] =
    orientation === "horizontal"
      ? ["ArrowLeft", "ArrowRight"]
      : ["ArrowUp", "ArrowDown"];
  if (key === "Home") return 0;
  if (key === "End") return count - 1;
  // From outside the list, back enters at the end and forward at the start.
  if (at < 0 && key === back) return count - 1;
  const to = key === back ? at - 1 : key === forward ? at + 1 : undefined;
  if (to === undefined) return undefined;
  return wrap ? (to + count) % count : Math.min(Math.max(to, 0), count - 1);
}

/** A printable key without a command modifier: input for type-ahead. */
export const isTypeAheadKey = (event: KeyboardEvent): boolean =>
  event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey;

/** Collects keys typed within half a second of each other into one lower-case search string. */
export class TypeAhead {
  #typed = "";
  #at = 0;

  /** True while a run is under way; a space then belongs to the label being typed. */
  get running(): boolean {
    return Date.now() - this.#at < 500;
  }

  /** Adds `key` and returns the search string. */
  push(key: string): string {
    const lower = key.toLowerCase();
    this.#typed = this.running ? this.#typed + lower : lower;
    this.#at = Date.now();
    return this.#typed;
  }
}

/**
 * The index of the first item from `at` whose text starts with `typed`, wrapping. A new key
 * looks past the current item; a longer run may stay on it; one letter repeated ("ss") cycles
 * through the items it starts.
 */
export function typeAheadMatch(
  typed: string,
  at: number,
  count: number,
  textAt: (index: number) => string,
): number | undefined {
  const search = /^(.)\1+$/.test(typed) ? typed.charAt(0) : typed;
  const start = search.length > 1 ? at : at + 1;
  for (let i = 0; i < count; i++) {
    const index = (((start + i) % count) + count) % count;
    if (textAt(index).toLowerCase().startsWith(search)) return index;
  }
  return undefined;
}
