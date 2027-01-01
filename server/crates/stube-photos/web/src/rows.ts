/**
 * Where the photos of a month go: one block per day, each in rows of about `target` pixels with
 * every photo in its own proportions, or three squares across on a phone.
 */

export interface Sized {
  readonly taken_local: string;
  readonly w?: number | null;
  readonly h?: number | null;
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
  /** All items in one block, whatever their days: an album has no day headings. */
  readonly flat?: boolean;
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

/** Three across on a phone; a wider window that is still narrow takes four. */
const squaresAcross = (width: number): number => (width < 560 ? 3 : 4);
/** A photo is drawn between twice as tall as wide and three times as wide as tall. */
const ratioOf = ({ w, h }: Sized): number =>
  w && h ? Math.min(3, Math.max(0.5, w / h)) : 1;

export function layoutMonth(
  items: readonly Sized[],
  options: RowOptions,
): MonthRows {
  const { width, target, gap, heading, square, flat = false } = options;
  const boxes: Box[] = [];
  const days: Day[] = [];
  let top = 0;
  let first = 0;
  while (first < items.length) {
    const date = items[first]?.taken_local.slice(0, 10) ?? "";
    let end = flat ? items.length : first + 1;
    while (items[end]?.taken_local.startsWith(date)) end += 1;
    let y = top + heading;
    if (square) {
      const squares = squaresAcross(width);
      const side = (width - gap * (squares - 1)) / squares;
      for (let i = first; i < end; i += 1) {
        const column = (i - first) % squares;
        boxes.push({
          top: y + Math.floor((i - first) / squares) * (side + gap),
          left: column * (side + gap),
          width: side,
          height: side,
        });
      }
      y += Math.ceil((end - first) / squares) * (side + gap);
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
  const squares = squaresAcross(width);
  const side = square ? (width - gap * (squares - 1)) / squares : target;
  const across = square
    ? squares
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
  return nearestInRow(boxes, i, step, from.left + from.width / 2);
}

/** In the row that starts at `start`, walking by `step`, the photo whose middle is nearest `middle`. */
export function nearestInRow(
  boxes: readonly Box[],
  start: number,
  step: -1 | 1,
  middle: number,
): number | null {
  const row = boxes[start]?.top;
  if (row === undefined) return null;
  const off = (box: Box | undefined): number =>
    box ? Math.abs(box.left + box.width / 2 - middle) : Infinity;
  let best = start;
  for (let i = start; boxes[i]?.top === row; i += step)
    if (off(boxes[i]) < off(boxes[best])) best = i;
  return best;
}

/** The photos that reach into `from`…`to`, as a range; rows never go up the list. */
export function between(
  boxes: readonly Box[],
  from: number,
  to: number,
): { first: number; end: number } {
  const after = (past: (box: Box) => boolean): number => {
    let low = 0;
    let high = boxes.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      const box = boxes[middle];
      if (box && past(box)) high = middle;
      else low = middle + 1;
    }
    return low;
  };
  return {
    first: after((box) => box.top + box.height > from),
    end: after((box) => box.top >= to),
  };
}

/** The corners of a day's block that this photo draws, as a `border-radius`. */
export function corners(
  month: MonthRows,
  index: number,
  radius: string,
): string {
  const day = month.days.find(
    (each) => index >= each.first && index < each.end,
  );
  const box = month.boxes[index];
  if (!day || !box) return "0";
  const top = box.top === month.boxes[day.first]?.top;
  const bottom = box.top === month.boxes[day.end - 1]?.top;
  const left = box.left === 0;
  const right = index + 1 >= day.end || month.boxes[index + 1]?.top !== box.top;
  return [top && left, top && right, bottom && right, bottom && left]
    .map((on) => (on ? radius : "0"))
    .join(" ");
}
