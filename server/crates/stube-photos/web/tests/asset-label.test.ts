import { describe, expect, it } from "vitest";
import { assetLabel, type TimelineAsset } from "../src/timeline.ts";
import { photo } from "./albums-helpers.ts";

const taken = (taken_local: string, kind = "photo") =>
  photo(1, { taken_local, kind }) as unknown as TimelineAsset;

describe("What a photo without a name is called", () => {
  it("says_the_day_and_the_minute_in_words", () => {
    expect(assetLabel(taken("2026-12-24 10:49:13.520108"), "en-GB")).toMatch(
      /^Photo from 24 December 2026(,| at) 10:49$/,
    );
  });

  it("follows_the_viewers_language", () => {
    expect(assetLabel(taken("2026-12-24 10:49:13.520108"), "de")).toMatch(
      /24\. Dezember 2026 um 10:49$/,
    );
  });

  it("says_an_early_hour_in_words_too", () => {
    expect(assetLabel(taken("2026-12-29 07:52:02.162782"), "de")).toBe(
      "Photo from 29. Dezember 2026 um 07:52",
    );
  });

  it("does_not_pass_the_date_of_a_file_off_as_the_day_of_the_photo", () => {
    const undated = {
      ...taken("2026-12-29 07:52:02.162782"),
      no_capture_date: true,
    };
    expect(assetLabel(undated, "en-GB")).toBe(
      "Photo, file from 29 December 2026",
    );
    expect(assetLabel({ ...undated, kind: "video" }, "en-GB")).toBe(
      "Video, file from 29 December 2026",
    );
  });

  it("names_the_day_the_timeline_shows_it_under_in_every_time_zone", () => {
    for (const time of ["00:05:00", "23:55:00"])
      expect(
        assetLabel(
          { ...taken(`2026-12-29 ${time}`), no_capture_date: true },
          "de",
        ),
      ).toMatch(/ 29\. Dezember 2026$/);
  });

  it("says_what_a_video_is", () => {
    expect(assetLabel(taken("2026-12-24T10:49:13", "video"), "en-GB")).toMatch(
      /^Video from 24 December 2026/,
    );
  });

  it("keeps_a_time_it_cannot_read", () => {
    expect(assetLabel(taken("some day"), "en-GB")).toBe("Photo from some day");
  });
});
