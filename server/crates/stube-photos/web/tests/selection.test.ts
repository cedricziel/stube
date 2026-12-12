import { describe, expect, it } from "vitest";
import {
  add,
  clear,
  coverage,
  empty,
  extend,
  has,
  prune,
  rangeIds,
  SELECTION_CAP,
  toggle,
  toggleMonth,
} from "../src/selection.ts";

const ids = (count: number, from = 0) => Array.from({ length: count }, (_, n) => `a${String(from + n)}`);

describe("selection", () => {
  it("toggle_adds_and_removes", () => {
    const first = toggle(empty, "a1");
    expect(first.refused).toBe(false);
    expect(has(first.selection, "a1")).toBe(true);
    expect(first.selection.anchor).toBe("a1");

    const second = toggle(first.selection, "a2");
    expect(second.selection.ids.size).toBe(2);
    expect(second.selection.anchor).toBe("a2");

    const third = toggle(second.selection, "a1");
    expect(has(third.selection, "a1")).toBe(false);
    expect(third.selection.ids.size).toBe(1);
    // The original is not changed: a selection is a value.
    expect(has(second.selection, "a1")).toBe(true);
    expect(clear().ids.size).toBe(0);
  });

  it("prune_drops_absent_ids_keeps_transient", () => {
    const { selection } = add(empty, ["a1", "a2", "a3"]);
    // `held` is what the grid still holds: what is listed, and what a month whose read failed
    // transiently kept (a2). a3 is gone, a1 was removed.
    const kept = prune(selection, new Set(["a2"]));

    expect([...kept.ids]).toEqual(["a2"]);
    expect(prune(selection, new Set(["a1", "a2", "a3", "a4"]))).toBe(selection);
    // The anchor goes with its id.
    expect(prune(toggle(empty, "a1").selection, new Set()).anchor).toBeNull();
  });

  it("cap_at_500_refuses_whole_change", () => {
    const full = add(empty, ids(SELECTION_CAP));
    expect(full.refused).toBe(false);
    expect(full.selection.ids.size).toBe(500);

    const more = add(full.selection, ids(2, SELECTION_CAP));
    expect(more.refused).toBe(true);
    expect(more.selection).toBe(full.selection);

    const one = toggle(full.selection, "a500");
    expect(one.refused).toBe(true);
    expect(one.selection).toBe(full.selection);
    // Taking one off is always allowed, and ids already in do not count twice.
    expect(toggle(full.selection, "a0").refused).toBe(false);
    expect(add(full.selection, ["a0", "a1"]).refused).toBe(false);
    // A change that would go past the cap by one adds nothing at all.
    const near = add(empty, ids(SELECTION_CAP - 1)).selection;
    const over = add(near, ["x1", "x2"]);
    expect(over.refused).toBe(true);
    expect(over.selection.ids.size).toBe(SELECTION_CAP - 1);
  });

  it("range_from_anchor_in_grid_order", () => {
    const grid = ["a", "b", "c", "d", "e"];
    expect(rangeIds(grid, "b", "d")).toEqual(["b", "c", "d"]);
    // Towards the start of the grid, the range still reads in grid order.
    expect(rangeIds(grid, "d", "b")).toEqual(["b", "c", "d"]);
    expect(rangeIds(grid, "c", "c")).toEqual(["c"]);
    // With no anchor, or one the grid no longer holds, only the target.
    expect(rangeIds(grid, null, "d")).toEqual(["d"]);
    expect(rangeIds(grid, "gone", "d")).toEqual(["d"]);

    const first = toggle(empty, "b").selection;
    const second = extend(first, grid, "d");
    expect([...second.selection.ids]).toEqual(["b", "c", "d"]);
    // The anchor stays where the range began, so the next one extends from it too.
    expect(second.selection.anchor).toBe("b");
    expect([...extend(second.selection, grid, "a").selection.ids].sort()).toEqual(["a", "b", "c", "d"]);
  });

  it("range_across_months", () => {
    // Two months, newest first, as the grid walks them.
    const july = ["j1", "j2", "j3"];
    const june = ["n1", "n2"];
    const grid = [...july, ...june];

    const change = extend(toggle(empty, "j2").selection, grid, "n1");

    expect([...change.selection.ids]).toEqual(["j2", "j3", "n1"]);
    expect(change.refused).toBe(false);
    const over = extend(
      add(empty, ids(SELECTION_CAP - 1)).selection,
      [`a${String(SELECTION_CAP - 2)}`, "x1", "x2"],
      "x2",
    );
    // Pushing past the cap refuses the whole range.
    expect(over.refused).toBe(true);
    expect(over.selection.ids.size).toBe(SELECTION_CAP - 1);
  });

  it("month_toggle_full_and_mixed", () => {
    const month = ["m1", "m2", "m3"];
    expect(coverage(empty, month)).toBe("none");
    expect(coverage(empty, [])).toBe("none");

    const some = toggle(empty, "m2").selection;
    expect(coverage(some, month)).toBe("some");

    // A mixed month is completed, a full one is emptied.
    const all = toggleMonth(some, month);
    expect(coverage(all.selection, month)).toBe("all");
    expect(all.selection.ids.size).toBe(3);
    const none = toggleMonth(all.selection, month);
    expect(coverage(none.selection, month)).toBe("none");
    expect(none.selection.ids.size).toBe(0);
    // Ids of other months stay.
    expect([...toggleMonth(add(empty, ["x", "m1"]).selection, month).selection.ids].sort()).toEqual([
      "m1",
      "m2",
      "m3",
      "x",
    ]);

    const full = add(empty, ids(SELECTION_CAP)).selection;
    const refused = toggleMonth(full, month);
    expect(refused.refused).toBe(true);
    expect(refused.selection).toBe(full);
  });
});
