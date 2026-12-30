/**
 * Whether a window holds input a link must not replace: text the person typed and has not
 * cleared, or an open dialog. Apps render in shadow roots and need not report either.
 */

/** Controls without text to lose. A search is typed again in a moment. */
const TEXTLESS = new Set([
  "button",
  "checkbox",
  "color",
  "file",
  "hidden",
  "image",
  "radio",
  "range",
  "reset",
  "search",
  "submit",
]);

const holdsText = (el: EventTarget): el is HTMLElement =>
  el instanceof HTMLTextAreaElement ||
  (el instanceof HTMLInputElement && !TEXTLESS.has(el.type)) ||
  (el instanceof HTMLElement && el.isContentEditable);

const textOf = (el: HTMLElement): string =>
  el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement
    ? el.value
    : el.textContent;

const openDialog = (root: ParentNode): boolean =>
  root.querySelector("dialog[open]") !== null ||
  [...root.querySelectorAll("*")].some(
    (el) => el.shadowRoot !== null && openDialog(el.shadowRoot),
  );

/** Watches a window's frame from now on; `holds` answers at any later moment. */
export function watchInput(frame: HTMLElement): {
  readonly holds: () => boolean;
  readonly stop: () => void;
} {
  const typed = new Set<HTMLElement>();
  const note = (event: Event): void => {
    // The first of the path is the field itself, also from inside a shadow root.
    const [field] = event.composedPath();
    if (field && holdsText(field)) typed.add(field);
  };
  frame.addEventListener("input", note, true);
  return {
    holds: () => {
      // A field that left the page took its text with it.
      for (const el of typed) if (!el.isConnected) typed.delete(el);
      return [...typed].some((el) => textOf(el) !== "") || openDialog(frame);
    },
    stop: () => {
      frame.removeEventListener("input", note, true);
      typed.clear();
    },
  };
}
