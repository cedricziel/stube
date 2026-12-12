import { describe, expect, it } from "vitest";
import { add, clear, empty, has, prune, SELECTION_CAP, toggle } from "../src/selection.ts";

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
});
