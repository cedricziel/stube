import { tick } from "svelte";
import { zoomedIn } from "./zoom.ts";

/**
 * Tells a scroll area how much of it the keyboard covers while somebody writes in it, as
 * `--keyboard`, for its style to end above that. Safari lays its keyboard over the page and moves
 * the whole window instead, which hides the line one writes in; the window is moved back. An app's
 * web view gets smaller, and nothing is left to do. The area is the last thing in its parent.
 *
 * On a phone held sideways the keyboard leaves room for a few lines. The parent is marked with
 * `data-low` then, so that what stands above and below the text can give up its room.
 */
const LOW = 260;
export function aboveKeyboard(area: HTMLElement): (() => void) | undefined {
  const seen = window.visualViewport;
  const room = area.parentElement;
  if (!seen || !room || !window.matchMedia("(pointer: coarse)").matches) return;
  let under = 0;
  const fit = (): void => {
    if (zoomedIn(seen)) return;
    // A field elsewhere, such as in a dialog, is brought into view by moving the window.
    const here = area.matches(":focus-within");
    room.toggleAttribute("data-low", here && seen.height < LOW);
    // Not the area's own end: a margin larger than the room pushes that out of place.
    // Safari may have moved the page already, by more than the keyboard covers.
    const end = room.getBoundingClientRect().bottom + window.scrollY;
    const next = here ? Math.max(0, Math.round(end - seen.height)) : 0;
    if (next !== under) {
      under = next;
      area.style.setProperty("--keyboard", `${String(under)}px`);
    }
    if (under && (window.scrollY || seen.offsetTop)) window.scrollTo(0, 0);
  };
  const over = new AbortController();
  seen.addEventListener("resize", fit, over);
  seen.addEventListener("scroll", fit, over);
  area.addEventListener("focusin", fit, over);
  // An app's web view tells about the keyboard first and lays the page out smaller after that.
  const laid = new ResizeObserver(fit);
  laid.observe(room);
  return () => {
    over.abort();
    laid.disconnect();
    room.removeAttribute("data-low");
    area.style.removeProperty("--keyboard");
  };
}

/**
 * The same for a scroll area with a form, which also keeps the field with the focus in view while
 * the area changes its height. A form that is low enough is shown whole, with its buttons.
 */
export function formAboveKeyboard(area: HTMLElement): () => void {
  const height = (): number => area.getBoundingClientRect().height;
  let before = height();
  const follow = async (): Promise<void> => {
    const room = height();
    // It was hidden before, when it had no height.
    const less = room < before || !before;
    before = room;
    // A title bar that gives up its room for the keyboard moves the field too.
    if (!less && !area.closest("[data-low]")) return;
    // What the page changes for its new height comes first.
    await tick();
    const field = (area.getRootNode() as Document | ShadowRoot).activeElement;
    if (!field || field === area || !area.contains(field)) return;
    const form = field.closest("form");
    const whole = form && form.getBoundingClientRect().height <= room;
    (whole ? form : field).scrollIntoView({ block: "nearest" });
  };
  const size = new ResizeObserver(() => void follow());
  size.observe(area);
  const release = aboveKeyboard(area);
  return () => {
    size.disconnect();
    release?.();
  };
}
