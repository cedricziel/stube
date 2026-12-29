import { keyOf } from "./notes/tree.ts";

/** Goes to the heading that says `wanted` in a formatted note, for the eye and for the keyboard. */
export function goToHeading(note: HTMLElement | undefined, wanted: string | undefined): void {
  if (!note || !wanted) return;
  const found = [...note.querySelectorAll<HTMLElement>(":is(h2, h3, h4, h5, h6)")].find(
    (heading) => keyOf(heading.textContent.trim()) === keyOf(wanted),
  );
  if (!found) return;
  found.tabIndex = -1;
  found.focus({ preventScroll: true });
  found.scrollIntoView();
}
