import { describe, expect, it } from "vitest";
import { detailRows, type AssetDetails } from "../src/asset.ts";

const details = (place: AssetDetails["place"]): AssetDetails =>
  ({
    id: "stube:photos:asset:1",
    kind: "photo",
    file_name: "a.jpg",
    taken_local: "2026-07-12 10:00:00.0",
    tz_offset_min: null,
    camera: { make: null, model: null, lens: null, f_number: null, exposure_s: null, iso: null, focal_mm: null },
    description: null,
    width: null,
    height: null,
    duration_ms: null,
    place,
  }) as AssetDetails;

const placeRow = (place: AssetDetails["place"]) => detailRows(details(place)).find(([term]) => term === "Place")?.[1];

describe("the Place row", () => {
  it("names the country, not its code", () => {
    expect(placeRow({ city: "Munich", region: "Bavaria", country: "DE", country_name: "Germany" })).toBe(
      "Munich, Bavaria, Germany",
    );
  });

  it("shows the code when the server sent no name", () => {
    expect(placeRow({ city: "Munich", region: "Bavaria", country: "DE" })).toBe("Munich, Bavaria, DE");
  });

  it("is a city alone beside a border and absent without a place", () => {
    expect(placeRow({ city: "Konstanz", region: null, country: null })).toBe("Konstanz");
    expect(placeRow(undefined)).toBeUndefined();
  });
});
