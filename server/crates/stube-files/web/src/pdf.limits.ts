/**
 * What a page of a PDF may ask for. PDF.js runs some lists of steps inside a step of the page: the
 * tile of a pattern and the letters of a Type 3 font. The build (`vite.config.ts`) makes PDF.js ask
 * here before each of those too.
 */

/**
 * Numbers in the lines and shapes drawn in one go. A worker told to end finishes that first: 600,000
 * take it some seconds. The window, which draws where no worker can, stands still meanwhile.
 */
const MOST_DRAWING = { worker: 600_000, window: 100_000 };
/**
 * Numbers in one filled shape or clip, three for each straight piece. With twice as many WebKit
 * takes 15 seconds to fill a shape and leaves the paper empty without an error. Lines are fine.
 */
const MOST_FILLED = 150_000;
/** PDF.js lets the window work, or the worker end, only after this many steps of the page itself. */
const BATCH = 11;
/** Steps of one page. A step takes about 350 bytes, and a tab of a phone has little more than 1 GB. */
export const MOST_STEPS = 1_000_000;
/**
 * Steps in all inner lists of one page together. Each list reaches the window in one piece, which
 * holds it up: 300,000 steps took 0.6 seconds and 1.4 GB.
 */
const MOST_INNER = 100_000;
/** No step of PDF.js: whoever draws a list that ends with it fails, and the page says so. */
const REFUSED = 0;

type Ops = Readonly<Record<"constructPath" | "stroke" | "closeStroke", number>>;

/** The numbers in the path of a step; throws for a shape too large to fill. */
function numbersIn(ops: Ops, step: number | undefined, args: unknown): number {
  if (step !== ops.constructPath) return 0;
  const [paint, [path]] = args as [number, [ArrayLike<number> | null]];
  const numbers = path?.length ?? 0;
  if (
    numbers > MOST_FILLED &&
    paint !== ops.stroke &&
    paint !== ops.closeStroke
  )
    throw new Error("Too large a shape");
  return numbers;
}

interface List {
  readonly length: number;
  readonly _streamSink?: unknown;
  addOp(step: number, args: null): void;
}
const inner = new WeakMap<object, number>();
const counted = new WeakMap<List, number>();

/** While the inner `list` is read for the page of `task`: ends it once the page has too many inner steps. */
export function endsHere(task: object, list: List): boolean {
  // The page's own list goes out in small pieces.
  if (list._streamSink) return false;
  const steps = (inner.get(task) ?? 0) + list.length - (counted.get(list) ?? 0);
  inner.set(task, steps);
  counted.set(list, list.length);
  if (steps <= MOST_INNER) return false;
  list.addOp(REFUSED, null);
  return true;
}

/** What was drawn of a page. A step costs the numbers in its own path and in the lists it runs. */
class Drawn {
  innerSteps = 0;
  /** The costs of the last steps, and their sum. */
  readonly #costs = Array<number>(BATCH).fill(0);
  #at = 0;
  #numbers = 0;

  nextStep(): void {
    this.#at = (this.#at + 1) % BATCH;
    this.#numbers -= this.#costs[this.#at] ?? 0;
    this.#costs[this.#at] = 0;
  }

  add(numbers: number): void {
    this.#costs[this.#at] = (this.#costs[this.#at] ?? 0) + numbers;
    this.#numbers += numbers;
    if (
      this.#numbers >
      MOST_DRAWING[typeof document === "undefined" ? "worker" : "window"]
    )
      throw new Error("Too much to draw");
  }
}
const pages = new WeakMap<object, Drawn>();
/** The page being drawn: its inner lists run to their end within one of its own steps. */
let page = new Drawn();

/** Before each step that `graphics` draws; throws when the page asks for too much. */
export function countStep(
  graphics: object,
  isInner: boolean,
  ops: Ops,
  step: number | undefined,
  args: unknown,
): true {
  if (isInner) {
    if (++page.innerSteps > MOST_STEPS) throw new Error("Too many steps");
  } else {
    page = pages.get(graphics) ?? new Drawn();
    pages.set(graphics, page);
    page.nextStep();
  }
  page.add(numbersIn(ops, step, args));
  return true;
}
