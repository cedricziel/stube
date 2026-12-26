/**
 * Where the photos of a month go: one block per day, each in rows of about `target` pixels with
 * every photo in its own proportions, or three squares across on a phone.
 */

export interface Sized {
  readonly taken_local: string;
  readonly w: number | null;
  readonly h: number | null;
}

export interface RowOptions {
  readonly width: number;
  /** The height a row aims for. */
  readonly target: number;
  readonly gap: number;
  /** The height of a day's heading. */
  readonly heading: number;
  /** Three squares across instead of proportional rows. */
  readonly square: boolean;
}

export interface Box {
  readonly top: number;
  readonly left: number;
  readonly width: number;
  readonly height: number;
}

export interface Day {
  /** `YYYY-MM-DD`. */
  readonly date: string;
  readonly top: number;
  readonly height: number;
  /** The photos of the day: `first` up to, not including, `end`. */
  readonly first: number;
  readonly end: number;
}

export interface MonthRows {
  /** One per photo, in the order given. */
  readonly boxes: readonly Box[];
  readonly days: readonly Day[];
  readonly height: number;
}

const SQUARES = 3;
/** A photo is drawn between twice as tall as wide and three times as wide as tall. */
const ratioOf = ({ w, h }: Sized): number =>
  w && h ? Math.min(3, Math.max(0.5, w / h)) : 1;

export function layoutMonth(
  items: readonly Sized[],
  options: RowOptions,
): MonthRows {
  const { width, target, gap, heading, square } = options;
  const boxes: Box[] = [];
  const days: Day[] = [];
  let top = 0;
  let first = 0;
  while (first < items.length) {
    const date = items[first]?.taken_local.slice(0, 10) ?? "";
    let end = first + 1;
    while (items[end]?.taken_local.startsWith(date)) end += 1;
    let y = top + heading;
    if (square) {
      const side = (width - gap * (SQUARES - 1)) / SQUARES;
      for (let i = first; i < end; i += 1) {
        const column = (i - first) % SQUARES;
        boxes.push({
          top: y + Math.floor((i - first) / SQUARES) * (side + gap),
          left: column * (side + gap),
          width: side,
          height: side,
        });
      }
      y += Math.ceil((end - first) / SQUARES) * (side + gap);
    } else {
      let start = first;
      while (start < end) {
        let stop = start;
        let ratios = 0;
        // Takes photos until the row, at the target height, reaches the width.
        do {
          const item = items[stop];
          if (item) ratios += ratioOf(item);
          stop += 1;
        } while (
          stop < end &&
          ratios * target + gap * (stop - start - 1) < width
        );
        const room = width - gap * (stop - start - 1);
        const full = ratios * target >= room;
        const height = full ? room / ratios : target;
        let left = 0;
        for (const item of items.slice(start, stop)) {
          boxes.push({ top: y, left, width: ratioOf(item) * height, height });
          left += ratioOf(item) * height + gap;
        }
        y += height + gap;
        start = stop;
      }
    }
    days.push({ date, top, height: y - top, first, end });
    top = y;
    first = end;
  }
  return { boxes, days, height: top };
}

/** The height a month is given before its photos are read, when only their number is known. */
export function estimateMonth(count: number, options: RowOptions): number {
  const { width, target, gap, heading, square } = options;
  const side = square ? (width - gap * (SQUARES - 1)) / SQUARES : target;
  const across = square
    ? SQUARES
    : Math.max(1, Math.round(width / (target * 1.35)));
  return heading + Math.max(1, Math.ceil(count / across)) * (side + gap);
}

/** The photo in the next row up (`-1`) or down (`1`) whose middle is nearest; `null` past the end. */
export function neighbour(
  boxes: readonly Box[],
  index: number,
  step: -1 | 1,
): number | null {
  const from = boxes[index];
  if (!from) return null;
  let i = index + step;
  while (boxes[i]?.top === from.top) i += step;
  const row = boxes[i]?.top;
  if (row === undefined) return null;
  const middle = from.left + from.width / 2;
  let best = i;
  for (; boxes[i]?.top === row; i += step) {
    const off = Math.abs(
      (boxes[i]?.left ?? 0) + (boxes[i]?.width ?? 0) / 2 - middle,
    );
    const held = boxes[best];
    if (held && off < Math.abs(held.left + held.width / 2 - middle)) best = i;
  }
  return best;
}
