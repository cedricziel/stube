/** A point on the screen, in pixels. */
export interface Point {
  readonly x: number;
  readonly y: number;
}

/** How far a drag has to go sideways to count as a swipe, in pixels. */
export const SWIPE_DISTANCE = 48;
/** The shortest flick that still counts, as long as it is quick. */
export const SWIPE_FLICK_DISTANCE = 24;
/** How quick that flick is, in pixels per millisecond. */
export const SWIPE_FLICK_SPEED = 0.3;
/** How much further a swipe goes sideways than up or down; anything less is a vertical drag. */
export const SWIPE_DOMINANCE = 1.5;

/**
 * What a drag from `start` to `end` that took `elapsedMs` asks for: 1 for the next asset (a swipe
 * to the left), -1 for the previous one (a swipe to the right), 0 for anything else. A drag has to
 * go sideways by `SWIPE_DISTANCE`, or by `SWIPE_FLICK_DISTANCE` at `SWIPE_FLICK_SPEED`, and
 * further sideways than vertically by `SWIPE_DOMINANCE`.
 */
export function swipeStep(
  start: Point,
  end: Point,
  elapsedMs: number,
): -1 | 0 | 1 {
  const dx = end.x - start.x;
  const dy = end.y - start.y;
  const across = Math.abs(dx);
  if (across < SWIPE_FLICK_DISTANCE || across < SWIPE_DOMINANCE * Math.abs(dy))
    return 0;
  const quick = across / Math.max(elapsedMs, 1) >= SWIPE_FLICK_SPEED;
  if (across < SWIPE_DISTANCE && !quick) return 0;
  return dx < 0 ? 1 : -1;
}
