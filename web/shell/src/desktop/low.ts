import { createSubscriber } from "svelte/reactivity";
import { on } from "svelte/events";

/** A window that shows less than this has no room for a title bar beside what somebody writes. */
const LOW = 260;

/**
 * Whether the keyboard of a phone held sideways leaves only a few lines of the page, live; read
 * `current` in reactive code. Safari lays its keyboard over the page and shrinks only the visual
 * viewport.
 */
export function lowQuery(): { readonly current: boolean } {
  const seen = window.visualViewport;
  const touch = window.matchMedia("(pointer: coarse)").matches;
  const subscribe = createSubscriber((update) =>
    seen ? on(seen, "resize", update) : undefined,
  );
  return {
    get current() {
      subscribe();
      // Somebody who zooms in sees less of the page too, but has no keyboard open for it.
      return touch && seen !== null && seen.height * seen.scale < LOW;
    },
  };
}
