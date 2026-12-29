/**
 * Ends a scroll area where the keyboard begins, while somebody writes in it. Safari lays its
 * keyboard over the page and moves the whole window instead, which hides the line one writes in. An
 * app's web view gets smaller, and nothing is left to do. The area is the last thing in its parent.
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
    // Somebody who zooms in moves the window on purpose.
    if (seen.scale > 1.01) return;
    // A field elsewhere, such as in a dialog, is brought into view by moving the window.
    const here = area.matches(":focus-within");
    room.toggleAttribute("data-low", here && seen.height < LOW);
    // Not the area's own end: a margin larger than the room pushes that out of place.
    const end = room.getBoundingClientRect().bottom;
    const next = here ? Math.max(0, Math.round(end - seen.height)) : 0;
    if (next !== under) {
      under = next;
      area.style.marginBlockEnd = under ? `${String(under)}px` : "";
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
    area.style.marginBlockEnd = "";
  };
}
