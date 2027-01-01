import { describe, expect, it } from "vitest";
import { knownValue, leavesView, type StateFlag } from "../src/state.ts";
import type { TimelineAsset } from "../src/timeline.ts";

const item = (extra: Partial<TimelineAsset> = {}): TimelineAsset => ({
  id: "stube:photos:asset:00000000-0000-7000-8000-000000000001",
  taken_local: "2026-07-12T10:00:01",
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  thumbhash: null,
  thumb_v: "v1",
  ...extra,
});

describe("leavesView", () => {
  // Every flag, value and view: only a change that takes the asset out of the view leaves it.
  const leaving: [string, StateFlag, boolean][] = [
    ["timeline", "archived", true],
    ["archive", "archived", false],
    ["favourites", "favourite", false],
  ];
  for (const view of ["timeline", "favourites", "archive"])
    for (const flag of ["favourite", "archived"] as const)
      for (const value of [true, false]) {
        const expected = leaving.some(
          ([v, f, val]) => v === view && f === flag && val === value,
        );
        it(`${view}_${flag}_${String(value)}_${expected ? "leaves" : "stays"}`, () => {
          expect(leavesView(view, { flag, value })).toBe(expected);
        });
      }

  for (const flag of ["favourite", "archived"] as const)
    for (const value of [true, false])
      it(`album_${flag}_${String(value)}_stays`, () => {
        expect(leavesView("album", { flag, value })).toBe(false);
      });

  it("unknown_view_never_leaves", () => {
    expect(leavesView("hidden", { flag: "archived", value: true })).toBe(false);
  });
});

describe("knownValue", () => {
  it("album_takes_both_flags_from_the_item_and_never_from_the_view", () => {
    expect(knownValue(item({ archived: true }), "album", "archived")).toBe(
      true,
    );
    expect(knownValue(item({ archived: false }), "album", "archived")).toBe(
      false,
    );
    expect(knownValue(item(), "album", "archived")).toBeUndefined();
    expect(knownValue(item({ favourite: true }), "album", "favourite")).toBe(
      true,
    );
  });

  it("favourite_is_the_items_own", () => {
    expect(
      knownValue(item({ favourite: true }), "favourites", "favourite"),
    ).toBe(true);
    expect(knownValue(item(), "timeline", "favourite")).toBe(false);
  });

  it("archived_is_the_items_own_when_listed", () => {
    expect(knownValue(item({ archived: true }), "favourites", "archived")).toBe(
      true,
    );
    expect(
      knownValue(item({ archived: false }), "favourites", "archived"),
    ).toBe(false);
  });

  it("archived_follows_the_view_when_not_listed", () => {
    expect(knownValue(item(), "timeline", "archived")).toBe(false);
    expect(knownValue(item(), "archive", "archived")).toBe(true);
  });

  it("archived_is_unknown_in_favourites_without_the_field", () => {
    expect(knownValue(item(), "favourites", "archived")).toBeUndefined();
  });
});
