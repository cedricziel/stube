import { describe, expect, it } from "vitest";
import type { AssetDetails } from "../src/asset.ts";
import { detailRows } from "../src/asset-rows.ts";

const details = (place: AssetDetails["place"]): AssetDetails =>
  ({
    id: "stube:photos:asset:1",
    kind: "photo",
    file_name: "a.jpg",
    taken_local: "2026-07-12 10:00:00.0",
    tz_offset_min: null,
    sources: { taken: "exif" },
    camera: {
      make: null,
      model: null,
      lens: null,
      f_number: null,
      exposure_s: null,
      iso: null,
      focal_mm: null,
    },
    description: null,
    width: null,
    height: null,
    duration_ms: null,
    place,
  }) as AssetDetails;

const placeRow = (place: AssetDetails["place"]) =>
  detailRows(details(place)).find(([term]) => term === "Place")?.[1];

describe("the Place row", () => {
  it("names the country, not its code", () => {
    expect(
      placeRow({
        city: "Munich",
        region: "Bavaria",
        country: "DE",
        country_name: "Germany",
      }),
    ).toBe("Munich, Bavaria, Germany");
  });

  it("shows the code when the server sent no name", () => {
    expect(placeRow({ city: "Munich", region: "Bavaria", country: "DE" })).toBe(
      "Munich, Bavaria, DE",
    );
  });

  it("is a city alone beside a border and absent without a place", () => {
    expect(placeRow({ city: "Konstanz", region: null, country: null })).toBe(
      "Konstanz",
    );
    expect(placeRow(undefined)).toBeUndefined();
  });
});

describe("the Date row", () => {
  const dateRow = (more: Partial<AssetDetails>, locale: string) =>
    detailRows({ ...details(undefined), ...more }, locale).find(
      ([term]) => term === "Date",
    )?.[1];

  it("follows the member's language", () => {
    expect(dateRow({}, "de")).toBe(
      "12. Juli 2026 um 10:00:00 (time zone unknown)",
    );
  });

  it("names_only_the_day_a_photo_without_a_capture_date_is_listed_under", () => {
    for (const time of ["00:05:00", "23:55:00"]) {
      const undated = {
        taken_local: `2026-07-12 ${time}`,
        taken_at: `2026-07-12T${time}Z`,
        sources: { taken: "file-time" },
      };
      expect(dateRow(undated, "en-GB")).toBe(
        "12 July 2026 (no capture date; this is the day the file was added or last changed)",
      );
    }
  });

  it("says that the date was read from the file name", () => {
    expect(dateRow({ sources: { taken: "file-name" } }, "en-GB")).toMatch(
      /^12 July 2026(,| at) 10:00:00 \(taken from the file name; time zone unknown\)$/,
    );
  });
});
