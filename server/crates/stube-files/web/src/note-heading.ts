import { keyOf } from "./notes/tree.ts";

const slugOf = (words: string): string =>
  keyOf(words)
    .replace(/[^\p{L}\p{N}\p{M}_ -]/gu, "")
    .replaceAll(" ", "-");

/** Whether a link to `wanted` means the heading `words`, also as other programs write it: `my-boats`. */
export const isHeading = (words: string, wanted: string): boolean =>
  keyOf(words) === keyOf(wanted) || slugOf(words) === keyOf(wanted);

/**
 * Goes to the heading that says `wanted` in a formatted note, for the eye and for the keyboard. A
 * long note is drawn in steps, so this waits for the heading until no more follows or the person
 * does something else.
 */
export function goToHeading(
  note: HTMLElement | undefined,
  wanted: string | undefined,
): void {
  if (!note || !wanted) return;
  const go = (): boolean => {
    const found = [
      ...note.querySelectorAll<HTMLElement>(":is(h1, h2, h3, h4, h5, h6)"),
    ].find((heading) => isHeading(heading.textContent.trim(), wanted));
    if (!found) return false;
    found.tabIndex = -1;
    found.focus({ preventScroll: true });
    found.scrollIntoView();
    return true;
  };
  if (go()) return;
  const over = new AbortController();
  let quiet: ReturnType<typeof setTimeout>;
  const watch = new MutationObserver(() => {
    if (go()) over.abort();
    else wait();
  });
  const wait = (): void => {
    clearTimeout(quiet);
    quiet = setTimeout(() => {
      over.abort();
    }, 1000);
  };
  over.signal.addEventListener("abort", () => {
    clearTimeout(quiet);
    watch.disconnect();
  });
  for (const act of ["pointerdown", "wheel", "keydown"])
    window.addEventListener(
      act,
      () => {
        over.abort();
      },
      { capture: true, passive: true, signal: over.signal },
    );
  watch.observe(note, { childList: true, subtree: true });
  wait();
}
