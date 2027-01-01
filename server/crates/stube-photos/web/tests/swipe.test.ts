import { describe, expect, it } from "vitest";
import { swipeStep } from "../src/swipe.ts";

describe("Photos swipe", () => {
  it("swipe_step_thresholds_and_direction", () => {
    const at = (dx: number, dy: number, ms: number) =>
      swipeStep({ x: 200, y: 300 }, { x: 200 + dx, y: 300 + dy }, ms);
    const rows: [string, number, number, number, -1 | 0 | 1][] = [
      // name, dx, dy, ms, step
      ["a slow left drag of the distance goes next", -48, 0, 600, 1],
      ["a slow right drag of the distance goes previous", 48, 0, 600, -1],
      ["a slow drag just short of the distance is ignored", -47, 0, 600, 0],
      ["a quick short flick goes next", -24, 0, 60, 1],
      [
        "a short drag below the flick distance is ignored even when quick",
        -23,
        0,
        10,
        0,
      ],
      ["a short drag that is too slow is ignored", -30, 0, 200, 0],
      ["the flick velocity bound counts", -24, 0, 80, 1],
      ["a flick just under the velocity is ignored", 24, 0, 81, 0],
      ["a diagonal drag with horizontal dominance goes", -90, 60, 400, 1],
      ["a diagonal drag at the dominance bound goes", -90, 60, 300, 1],
      ["a diagonal drag under the dominance is vertical", -90, 61, 300, 0],
      ["a vertical drag is ignored", 10, -200, 100, 0],
      ["no movement is ignored", 0, 0, 100, 0],
      ["a zero duration counts as instant", -30, 0, 0, 1],
    ];
    for (const [name, dx, dy, ms, step] of rows)
      expect(at(dx, dy, ms), name).toBe(step);
  });
});
