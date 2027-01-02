import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { en } from "../src/texts/en.ts";

const docs = resolve(import.meta.dirname, "../../../../../docs");
const guide = readFileSync(resolve(docs, "photos-getting-started.md"), "utf8");
const section = guide.slice(
  guide.indexOf("## Download photos or an album"),
  guide.indexOf("## Regenerate the sample renders"),
);

describe("The guide to Download", () => {
  it("says_how_to_download_a_selection_and_an_album", () => {
    expect(section).toContain("Photos on the web");
    expect(section).toContain(`**${en.download.label}**`);
    expect(section).toContain("**Select**");
    expect(section).toContain(
      "choose **More album actions** (⋯) and **Download album**",
    );
    expect(section).toContain(`**${en.download.notStarted}**`);
  });

  it("says_where_download_is_not_offered", () => {
    expect(section).toContain("not offered for an album that shows no photos");
    expect(section).toContain("Download is unavailable through a shared link");
  });

  it("explains_how_to_save_an_album_in_ios_photos", () => {
    expect(section).toContain("iPhone or iPad");
    expect(section).toContain("Stube Photos");
    expect(section).toMatch(/open a nonempty album/i);
    expect(section).toContain("More actions → Save ZIP to Files");
    expect(section).toContain("**Prepare ZIP**");
    expect(section).toContain("pick a folder in Files");
    expect(section).toContain("cancel during the download or in Files");
    expect(section).not.toContain("nor in the Stube app yet");
  });

  it("says_what_is_coming_in_the_numbers_of_the_pictures", () => {
    expect(section).toContain("Downloading 12 items, about 31.2 MB.");
  });

  it("says_originals_keep_their_location", () => {
    expect(section).toMatch(/originals exactly as they are stored/);
    expect(section).toMatch(/where and when they were taken/);
  });

  it("explains_the_report_of_what_was_left_out", () => {
    expect(section).toContain("`_stube-skipped.txt`");
    expect(section).toContain(
      "2 photos could not be added. They were removed or are no longer available to you.",
    );
    expect(section).toContain("never names them");
    expect(section).toContain("`_stube-skipped-1.txt`");
  });

  it("points_at_pictures_that_exist", () => {
    for (const [, image] of section.matchAll(/\]\((images\/[^)]+)\)/g)) {
      expect(() => readFileSync(resolve(docs, image ?? ""))).not.toThrow();
    }
  });
});
