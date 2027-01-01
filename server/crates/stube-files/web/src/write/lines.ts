/** Which lines of two texts are the same. */

/** More work than this is not worth a pause in typing: what changed counts as one piece. */
const MOST_CELLS = 4_000_000;

/** A line of the first text and the same one of the second. */
export type Pair = readonly [number, number];

/** The lines with their ends, so that joining them gives the same bytes. */
export const linesOf = (text: string): string[] =>
  text.match(/[^\r\n]*(?:\r\n|\r|\n)|[^\r\n]+$/g) ?? [];

/** Pairs of equal lines, in order: a longest common sequence. */
export function matches(a: readonly string[], b: readonly string[]): Pair[] {
  const most = Math.min(a.length, b.length);
  let head = 0;
  while (head < most && a[head] === b[head]) head += 1;
  let tail = 0;
  while (
    tail < most - head &&
    a[a.length - 1 - tail] === b[b.length - 1 - tail]
  )
    tail += 1;
  const found: Pair[] = [];
  for (let n = 0; n < head; n++) found.push([n, n]);
  const rows = a.length - head - tail;
  const columns = b.length - head - tail;
  if (rows && columns && rows * columns <= MOST_CELLS) {
    const width = columns + 1;
    const longest = new Uint16Array((rows + 1) * width);
    const get = (i: number, j: number): number => longest[i * width + j] ?? 0;
    for (let i = rows - 1; i >= 0; i--)
      for (let j = columns - 1; j >= 0; j--)
        longest[i * width + j] =
          a[head + i] === b[head + j]
            ? get(i + 1, j + 1) + 1
            : Math.max(get(i + 1, j), get(i, j + 1));
    for (let i = 0, j = 0; i < rows && j < columns;)
      if (a[head + i] === b[head + j]) {
        found.push([head + i, head + j]);
        i += 1;
        j += 1;
      } else if (get(i + 1, j) >= get(i, j + 1)) i += 1;
      else j += 1;
  }
  for (let n = tail; n > 0; n--) found.push([a.length - n, b.length - n]);
  return found;
}
