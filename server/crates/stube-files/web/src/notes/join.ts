/**
 * Joins what two people changed in one note, when the changes stand apart (notes-daily-use design
 * D7). Anything else is undefined, and both texts are kept.
 */
import { markdown, propertiesOf } from "../write/grammar.ts";
import { linesOf, matches, type Pair } from "../write/lines.ts";

/** Each of these is one piece: half of a table from each person is no table. */
const WHOLE = new Set([
  "Table",
  "FencedCode",
  "CodeBlock",
  "HTMLBlock",
  "CommentBlock",
]);

/** Lines `from` up to `to`. */
interface Span {
  readonly from: number;
  readonly to: number;
}
/** These lines of the common text were replaced by those. */
interface Change extends Span {
  readonly lines: readonly string[];
}

export function joined(
  base: string,
  mine: string,
  theirs: string,
): string | undefined {
  const lines = linesOf(base);
  const whole = wholes(base, lines);
  const own = changes(lines, whole, mine);
  const others = changes(lines, whole, theirs);
  const all: Change[] = [];
  let i = 0;
  let j = 0;
  for (;;) {
    const a = own[i];
    const b = others[j];
    if (a && b && equal(a, b)) {
      all.push(a);
      i += 1;
      j += 1;
    } else if (a && (!b || a.to < b.from)) {
      all.push(a);
      i += 1;
    } else if (b && (!a || b.to < a.from)) {
      all.push(b);
      j += 1;
    } else if (a || b) return undefined;
    else break;
  }
  let text = "";
  let at = 0;
  for (const { from, to, lines: put } of all) {
    // The same change of both may touch what one of them did next to it.
    if (from < at) return undefined;
    text += lines.slice(at, from).join("") + put.join("");
    at = to;
  }
  return text + lines.slice(at).join("");
}

const equal = (a: Change, b: Change): boolean =>
  a.from === b.from &&
  a.to === b.to &&
  a.lines.length === b.lines.length &&
  a.lines.every((line, n) => line === b.lines[n]);

/** The lines of each table, code block and the properties of `text`. */
function wholes(text: string, lines: readonly string[]): Span[] {
  const found: Span[] = [];
  const mark = text.startsWith("\uFEFF") ? 1 : 0;
  // The grammar and the editor know one kind of line end, which keeps the number of the lines.
  const plain = lines.map((line) => line.replace(/[\r\n]+$/, ""));
  const first = plain[0]?.slice(mark);
  const source = plain.join("\n");
  const starts: number[] = [];
  let length = 0;
  for (const line of plain) {
    starts.push(length);
    length += line.length + 1;
  }
  const lineAt = (place: number): number => {
    let low = 0;
    let high = starts.length;
    while (high - low > 1) {
      const middle = (low + high) >> 1;
      if ((starts[middle] ?? 0) <= place) low = middle;
      else high = middle;
    }
    return low;
  };
  const top =
    first === undefined ? 0 : propertiesOf([first, ...plain.slice(1)]);
  if (top) found.push({ from: 0, to: lineAt(top) + 1 });
  markdown.parser.parse(source).iterate({
    enter: ({ name, from, to }) => {
      if (!WHOLE.has(name)) return true;
      found.push({
        from: lineAt(from),
        to: lineAt(Math.max(from, to - 1)) + 1,
      });
      return false;
    },
  });
  return found;
}

/** What turns `base` into `text`, in order. A block that was touched is one change as a whole. */
function changes(
  base: readonly string[],
  whole: readonly Span[],
  text: string,
): Change[] {
  const lines = linesOf(text);
  let same = matches(base, lines);
  const side = wholes(text, lines);
  for (;;) {
    const touched = [
      ...whole
        .filter((block) => broken(same, block, 0))
        .map((block) => ({ block, of: 0 as const })),
      ...side
        .filter((block) => broken(same, block, 1))
        .map((block) => ({ block, of: 1 as const })),
    ];
    const left = same.filter(
      (pair) =>
        !touched.some(
          ({ block, of }) => pair[of] >= block.from && pair[of] < block.to,
        ),
    );
    if (left.length === same.length) break;
    same = left;
  }
  const found: Change[] = [];
  let i = 0;
  let j = 0;
  for (const [a, b] of [...same, [base.length, lines.length] as const]) {
    if (a > i || b > j)
      found.push({ from: i, to: a, lines: lines.slice(j, b) });
    i = a + 1;
    j = b + 1;
  }
  return found;
}

/** Whether not all of `block` is as it was on the other side. */
function broken(same: readonly Pair[], block: Span, of: 0 | 1): boolean {
  const other = of === 0 ? 1 : 0;
  const inside = same.filter(
    (pair) => pair[of] >= block.from && pair[of] < block.to,
  );
  const first = inside[0];
  return (
    inside.length < block.to - block.from ||
    !first ||
    inside.some((pair, n) => pair[other] !== first[other] + n)
  );
}
