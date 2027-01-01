import { describe, expect, it } from "vitest";
import {
  estimateMonth,
  layoutMonth,
  neighbour,
  type Sized,
} from "../src/rows.ts";

const photo = (
  day: string,
  w: number | null = 1200,
  h: number | null = 800,
): Sized => ({
  taken_local: `${day}T10:00:00`,
  w,
  h,
});
const options = {
  width: 1000,
  target: 176,
  gap: 4,
  heading: 32,
  square: false,
};

describe("The rows of a month", () => {
  it("fills_a_full_row_and_keeps_every_photo_in_proportion", () => {
    const { boxes } = layoutMonth(
      Array.from({ length: 8 }, () => photo("2026-07-12")),
      options,
    );
    const first = boxes.filter((box) => box.top === boxes[0]?.top);

    expect(first.length).toBeGreaterThan(1);
    const last = first[first.length - 1];
    expect((last?.left ?? 0) + (last?.width ?? 0)).toBeCloseTo(1000, 5);
    for (const box of first) expect(box.width / box.height).toBeCloseTo(1.5, 5);
    expect(first[0]?.height).toBeLessThanOrEqual(176);
  });

  it("does_not_stretch_the_last_row_of_a_day", () => {
    const { boxes } = layoutMonth([photo("2026-07-12")], options);

    expect(boxes[0]).toMatchObject({ left: 0, height: 176, width: 264 });
  });

  it("starts_each_day_under_its_own_heading", () => {
    const { days, boxes, height } = layoutMonth(
      [photo("2026-07-12"), photo("2026-07-11")],
      options,
    );

    expect(days.map((day) => day.date)).toEqual(["2026-07-12", "2026-07-11"]);
    expect(boxes[0]?.top).toBe(32);
    expect(days[1]?.top).toBe(days[0]?.height);
    expect(boxes[1]?.top).toBe((days[1]?.top ?? 0) + 32);
    expect(height).toBe((days[0]?.height ?? 0) + (days[1]?.height ?? 0));
  });

  it("takes_a_photo_without_a_size_as_square_and_bounds_a_panorama", () => {
    const { boxes } = layoutMonth(
      [photo("2026-07-12", null, null), photo("2026-07-12", 9000, 1000)],
      options,
    );

    expect(boxes[0]?.width).toBe(boxes[0]?.height);
    expect((boxes[1]?.width ?? 0) / (boxes[1]?.height ?? 1)).toBeCloseTo(3, 5);
    // A very tall screenshot keeps a width that can be seen and pressed; the picture is cropped.
    const [tall] = layoutMonth(
      [photo("2026-07-12", 1000, 9000)],
      options,
    ).boxes;
    expect(tall?.width).toBe(88);
  });

  it("lays_three_squares_across_a_phone", () => {
    const { boxes } = layoutMonth(
      Array.from({ length: 4 }, () => photo("2026-07-12")),
      {
        ...options,
        width: 368,
        square: true,
      },
    );

    expect(boxes.map((box) => [box.left, box.width])).toEqual([
      [0, 120],
      [124, 120],
      [248, 120],
      [0, 120],
    ]);
    expect(boxes[3]?.top).toBe(32 + 124);
  });

  it("moves_up_and_down_to_the_photo_nearest_above_or_below", () => {
    const { boxes } = layoutMonth(
      Array.from({ length: 4 }, () => photo("2026-07-12")),
      {
        ...options,
        width: 368,
        square: true,
      },
    );

    expect(neighbour(boxes, 0, 1)).toBe(3);
    expect(neighbour(boxes, 2, 1)).toBe(3);
    expect(neighbour(boxes, 3, -1)).toBe(0);
    expect(neighbour(boxes, 0, -1)).toBeNull();
    expect(neighbour(boxes, 3, 1)).toBeNull();
  });

  it("guesses_the_height_of_a_month_from_its_count", () => {
    expect(estimateMonth(0, options)).toBe(32 + 180);
    expect(estimateMonth(40, options)).toBeGreaterThan(
      estimateMonth(10, options),
    );
  });
});
