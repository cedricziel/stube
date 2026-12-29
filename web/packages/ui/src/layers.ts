/**
 * Back closes what lies over the screen. Each open layer has its own history entry, a copy of
 * the one below with its depth, so going back closes the layer and stays on the screen. A layer
 * closed any other way takes its entry with it.
 * Importing this turns it on for every `Dialog`.
 */
import { layerHook } from "./layer-hook.ts";

const KEY = "stube:layer";

interface Layer {
  /** Closes the layer; false when it has to stay open. */
  readonly close: () => boolean;
}

const layers: Layer[] = [];
const ownSteps = new WeakSet<Event>();
/** Set until the browser has taken the entry of a layer that was closed here. */
let leaving = false;

const depth = (): number =>
  (history.state as { [KEY]?: number } | null)?.[KEY] ?? 0;

/** Adds the entries that open layers lack. */
function enter(): void {
  for (let next = depth() + 1; next <= layers.length; next++)
    history.pushState({ ...(history.state as object), [KEY]: next }, "");
}

function leave(): void {
  if (leaving || depth() <= layers.length) return;
  leaving = true;
  history.back();
}

function popped(event: PopStateEvent): void {
  const over = depth() - layers.length;
  if (!leaving && !over) return;
  ownSteps.add(event);
  if (leaving) {
    leaving = false;
    leave();
  } else if (over > 0) {
    // The entry of a layer that closed below a later one: the step goes on past it.
    history.back();
    return;
  } else {
    while (layers.length > depth() && layers.at(-1)?.close()) layers.pop();
  }
  enter();
}

// Registered on import, so it runs before the listeners that ask `isLayerStep`.
if (typeof window !== "undefined") window.addEventListener("popstate", popped);

layerHook.open = (close) => {
  const layer = { close };
  layers.push(layer);
  if (!leaving) enter();
  return () => {
    const at = layers.indexOf(layer);
    if (at < 0) return;
    layers.splice(at, 1);
    // Later, so that a navigation made while closing is already there.
    queueMicrotask(leave);
  };
};

/** Whether this `popstate` only opened or closed a layer, with no screen to go to. */
export const isLayerStep = (event: unknown): boolean =>
  ownSteps.has(event as Event);

/** Whether a layer's entry is still being removed; a history change now would be lost. */
export const leavingLayer = (): boolean => leaving;

/** Whether `entry` belongs to a layer that has closed: the next screen takes its place. */
export const closedLayer = (entry: unknown): boolean =>
  ((entry as { [KEY]?: number } | null)?.[KEY] ?? 0) > layers.length;

/** `next`, for a `replaceState` over an entry that is a layer's: it keeps the layer's mark. */
export function keepLayer(entry: unknown, next: object | null): object | null {
  const mark = (entry as { [KEY]?: number } | null)?.[KEY];
  return mark ? { ...next, [KEY]: mark } : next;
}
