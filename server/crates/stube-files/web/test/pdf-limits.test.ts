import { expect, it } from "vitest";
import { countStep } from "../src/pdf.limits.ts";

/** Where the window draws, 100,000 numbers may be drawn before it can work again. */
const OPS = { constructPath: 91, stroke: 20, closeStroke: 21 };
const LIGHT = 1;

const outer = (page: object) => countStep(page, false, OPS, LIGHT, null);
const line = (page: object, isInner: boolean, numbers: number) =>
  countStep(page, isInner, OPS, OPS.constructPath, [
    OPS.stroke,
    [new Float32Array(numbers)],
  ]);

it("lines_inside_several_steps_of_one_batch_count_together", () => {
  const page = {};
  outer(page);
  line({}, true, 90_000);
  outer(page);

  expect(() => line({}, true, 90_000)).toThrow("Too much to draw");
});

it("the_lines_of_a_page_and_those_inside_its_steps_count_together", () => {
  const page = {};
  line(page, false, 60_000);
  outer(page);

  expect(() => line({}, true, 60_000)).toThrow("Too much to draw");
});

it("lines_count_until_the_window_had_its_turn", () => {
  // PDF.js looks at the clock after every eleventh step.
  for (const [between, refused] of [
    [9, true],
    [10, false],
  ] as const) {
    const page = {};
    outer(page);
    line({}, true, 90_000);
    for (let step = 0; step < between; step++) outer(page);
    outer(page);
    const again = () => line({}, true, 90_000);

    if (refused) expect(again).toThrow("Too much to draw");
    else expect(again()).toBe(true);
  }
});

it("a_long_page_of_drawn_letters_is_drawn", () => {
  const page = {};
  for (let step = 0; step < 2_000; step++) {
    outer(page);
    for (let letter = 0; letter < 60; letter++) line({}, true, 150);
  }
});

it("two_pages_drawn_in_turns_do_not_count_together", () => {
  const [first, second] = [{}, {}];
  outer(first);
  line({}, true, 90_000);
  outer(second);
  line({}, true, 90_000);
  outer(first);

  expect(() => line({}, true, 90_000)).toThrow("Too much to draw");
});
