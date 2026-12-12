import { describe, expect, it } from "vitest";
import {
  bulkBody,
  bulkFailure,
  bulkLabels,
  bulkSummary,
  parseResults,
  problemTitle,
} from "../src/bulk.ts";
import { SELECTION_CAP } from "../src/selection.ts";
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

const ids = (count: number) => Array.from({ length: count }, (_, n) => `a${String(n)}`);

describe("bulk", () => {
  it("body_limits_to_cap", () => {
    expect(bulkBody(["a"], "favourite", true)).toEqual({ assets: ["a"], favourite: true });
    expect(bulkBody(ids(SELECTION_CAP), "archived", false)).toEqual({
      assets: ids(SELECTION_CAP),
      archived: false,
    });
    expect(() => bulkBody([], "favourite", true)).toThrow(RangeError);
    expect(() => bulkBody(ids(SELECTION_CAP + 1), "favourite", true)).toThrow(RangeError);
  });

  it("results_count_updated_and_missing", () => {
    const counts = parseResults({
      results: [{ status: "updated" }, { status: "updated" }, { status: "not_found" }],
    });

    expect(counts).toEqual({ updated: 2, missing: 1 });
    expect(parseResults({ results: [] })).toEqual({ updated: 0, missing: 0 });
  });

  it("unknown_status_counts_as_missing", () => {
    expect(
      parseResults({ results: [{ status: "updated" }, { status: "teleported" }, {}, null, 7] }),
    ).toEqual({ updated: 1, missing: 4 });
    // An answer without a list of results says nothing about what was written.
    expect(parseResults({})).toBeUndefined();
    expect(parseResults({ results: "updated" })).toBeUndefined();
    expect(parseResults(null)).toBeUndefined();
  });

  it("summary_singular_plural_and_missing", () => {
    expect(bulkSummary("archived", true, 12, 0)).toBe("Archived 12 photos");
    expect(bulkSummary("favourite", true, 1, 0)).toBe("Favourited 1 photo");
    expect(bulkSummary("favourite", false, 3, 0)).toBe("Unfavourited 3 photos");
    expect(bulkSummary("archived", false, 2, 0)).toBe("Unarchived 2 photos");
    expect(bulkSummary("archived", true, 10, 2)).toBe("Archived 10 photos; 2 are no longer available");
    expect(bulkSummary("archived", true, 0, 1)).toBe("Archived 0 photos; 1 is no longer available");
  });

  it("failure_messages_per_flag_and_value", () => {
    expect(bulkFailure("favourite", true)).toBe("The photos couldn't be favourited");
    expect(bulkFailure("favourite", false)).toBe("The photos couldn't be unfavourited");
    expect(bulkFailure("archived", true)).toBe("The photos couldn't be archived");
    expect(bulkFailure("archived", false)).toBe("The photos couldn't be unarchived");
  });

  it("problem_title_trims_and_falls_back", async () => {
    const answer = (body: string) => new Response(body, { status: 403 });

    expect(await problemTitle(answer('{"title":"  Not allowed \\n"}'))).toBe("Not allowed");
    expect(await problemTitle(answer("{}"))).toBe("");
    expect(await problemTitle(answer('{"title":7}'))).toBe("");
    expect(await problemTitle(answer('{"title":"   "}'))).toBe("");
    expect(await problemTitle(answer("not json"))).toBe("");
    expect(await problemTitle(answer("null"))).toBe("");
  });

  it("labels_unfavourite_only_when_all_favourite", () => {
    const some = [item({ favourite: true }), item({ favourite: false })];
    const all = [item({ favourite: true }), item({ favourite: true })];

    expect(bulkLabels(some, "timeline").favourite).toBe("Favourite");
    expect(bulkLabels(all, "timeline").favourite).toBe("Unfavourite");
    expect(bulkLabels([], "timeline").favourite).toBe("Favourite");
  });

  it("archive_label_undefined_when_any_unknown", () => {
    const known = [item({ archived: false }), item({ archived: false })];
    const mixed = [item({ archived: true }), item({ archived: false })];
    const unknown = [item({ archived: false }), item()];

    expect(bulkLabels(known, "favourites").archived).toBe("Archive");
    expect(bulkLabels([item({ archived: true })], "favourites").archived).toBe("Unarchive");
    // Only when every one is archived does the action undo it.
    expect(bulkLabels(mixed, "favourites").archived).toBe("Archive");
    expect(bulkLabels(unknown, "favourites").archived).toBeUndefined();
    // The timeline and the Archive view say it by themselves.
    expect(bulkLabels([item()], "timeline").archived).toBe("Archive");
    expect(bulkLabels([item()], "archive").archived).toBe("Unarchive");
    expect(bulkLabels([], "timeline").archived).toBeUndefined();
  });
});
