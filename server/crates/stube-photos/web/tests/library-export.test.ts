import { describe, expect, it } from "vitest";
import { readExport, xmpFor, type LibraryExport } from "../src/library-export.ts";
import type { Source } from "../src/library-source.ts";

const signal = new AbortController().signal;

export const json = (title: string, more: object = {}): string =>
  JSON.stringify({
    title,
    description: `About ${title}`,
    photoTakenTime: { timestamp: "1246450000" },
    geoData: { latitude: 0, longitude: 0, altitude: 0 },
    geoDataExif: { latitude: 46.5, longitude: -14.25, altitude: 12 },
    ...more,
  });

const source = (path: string, text = path): Source => ({
  path: path.normalize(),
  size: text.length,
  modified: 0,
  open: () => Promise.resolve(new Blob([text])),
});

const read = (files: Readonly<Record<string, string | null>>): Promise<LibraryExport> =>
  readExport(
    {
      sources: Object.entries(files).map(([path, text]) => source(path, text ?? path)),
      refused: [],
    },
    signal,
  );

const captions = (found: LibraryExport): Record<string, string | undefined> =>
  Object.fromEntries(found.items.map((item) => [item.name, item.details?.caption]));

describe("details", () => {
  it("reads_time_place_and_caption", async () => {
    const { items } = await read({
      "A/a.jpg": null,
      "A/a.jpg.json": json("a.jpg"),
    });
    expect(items[0]?.details).toEqual({
      taken: 1246450000000,
      caption: "About a.jpg",
      place: { latitude: 46.5, longitude: -14.25, altitude: 12 },
    });
    expect(items[0]?.note).toBeNull();
  });

  it("counters_keep_pictures_apart", async () => {
    const found = await read({
      "A/IMG_1.JPG": null,
      "A/IMG_1(1).JPG": null,
      "A/IMG_1(2).JPG": null,
      "A/IMG_1.JPG.json": json("zero"),
      "A/IMG_1.JPG(1).json": json("one"),
      "A/IMG_1.JPG.supplemental-metadata(2).json": json("two"),
    });
    expect(captions(found)).toEqual({
      "IMG_1.JPG": "About zero",
      "IMG_1(1).JPG": "About one",
      "IMG_1(2).JPG": "About two",
    });
  });

  it("cut_names_find_each_other", async () => {
    const long = "a_very_long_camera_name_that_goes_on_2019_0701";
    const found = await read({
      [`A/${long}x.jpg`]: null,
      [`A/${long}.json`]: json("long"),
      "A/20190701_101010_HDR_PORTRAIT.jpg": null,
      "A/20190701_101010_HDR_PORTRAIT.jpg.supplemen.json": json("cut"),
      "A/dot.jpg": null,
      "A/dot.jpg..json": json("dot"),
    });
    expect(Object.values(captions(found))).toEqual(["About cut", "About long", "About dot"]);
  });

  it("an_ambiguous_name_matches_nothing", async () => {
    const long = "a_very_long_camera_name_that_goes_on_2019_0701";
    const files = {
      [`A/${long}x.jpg`]: null,
      [`A/${long}y.jpg`]: null,
      [`A/${long}.json`]: json("unrelated.jpg"),
    };
    const found = await read(files);
    expect(found.items.map((i) => i.note)).toEqual([
      "No details found in the export",
      "No details found in the export",
    ]);
    expect(found.lines[0]?.note).toContain("No picture for these details");
    const decided = await read({
      ...files,
      [`A/${long}.json`]: json(`${long}y.jpg`),
    });
    expect(decided.items.map((i) => i.details !== null)).toEqual([false, true]);
  });

  it("edited_copies_and_live_videos_share_details", async () => {
    const found = await read({
      "A/IMG_1.HEIC": null,
      "A/IMG_1.MP4": null,
      "A/IMG_1-edited.jpg": null,
      "A/IMG_1-bearbeitet(1).jpg": null,
      "A/IMG_1(1).HEIC": null,
      "A/IMG_1.HEIC.json": json("IMG_1"),
      "A/IMG_1.HEIC(1).json": json("other"),
      "A/IMG_1-party.jpg": null,
      "A/PXL_1.MP": null,
      "A/PXL_1.MP.jpg": null,
      "A/PXL_1.MP.jpg.json": json("PXL_1"),
    });
    expect(captions(found)).toMatchObject({
      "IMG_1.MP4": "About IMG_1",
      "IMG_1-edited.jpg": "About IMG_1",
      "IMG_1-bearbeitet(1).jpg": "About other",
      "IMG_1-party.jpg": undefined,
      "PXL_1.MP": "About PXL_1",
    });
    expect(found.items.find((i) => i.name === "PXL_1.MP")).toMatchObject({
      kind: "video",
      mediaType: "video/mp4",
    });
  });

  it("names_match_across_unicode_forms", async () => {
    const found = await read({
      ["A/Köln.jpg".normalize("NFD")]: null,
      ["A/Köln.jpg.json".normalize("NFC")]: json("k"),
    });
    expect(found.items[0]?.details?.caption).toBe("About k");
  });

  it("broken_details_keep_the_picture", async () => {
    const found = await read({
      "A/a.jpg": null,
      "A/a.jpg.json": "{",
      "A/b.jpg": null,
      "A/b.jpg.json": " ".repeat(1024 * 1024 + 1),
      "A/c.jpg": null,
      "A/c.jpg.json": json("c", { photoTakenTime: { timestamp: "soon" } }),
    });
    expect(found.items.map((i) => i.note)).toEqual([
      "Its details could not be read",
      "Its details could not be read",
      "The export has no date for it",
    ]);
  });
});

describe("albums", () => {
  it("folders_become_albums_in_any_language", async () => {
    const found = await read({
      "T/Lib/Photos from 2019/a.jpg": null,
      "T/Lib/Fotos von 2018/a.jpg": null,
      "T/Lib/Fotos von 2018/Metadaten.json": JSON.stringify({
        title: "Fotos von 2018",
      }),
      "T/Lib/2017年の写真/a.jpg": null,
      "T/Lib/Archiv/a.jpg": null,
      "T/Lib/Holiday/a.jpg": null,
      "T/Lib/Holiday/métadonnées.json": JSON.stringify({
        title: "Holiday: Rome",
      }),
      "T/Lib/Holiday(1)/a.jpg": null,
      "T/Lib/Holiday(1)/metadata.json": JSON.stringify({
        title: "Holiday: Rome",
      }),
      "T/Lib/Summer 2019/a.jpg": null,
      "T/Lib/Summer 2019/metadata.json": JSON.stringify({
        title: "Summer 2019",
      }),
      "T/Lib/Garden/a.jpg": null,
      "T/Lib/loose.jpg": null,
    });
    expect(found.albums.map((a) => a.title)).toEqual(["Garden", "Holiday: Rome", "Holiday: Rome (2)", "Summer 2019"]);
  });
});

describe("everything else", () => {
  it("trash_is_left_out_and_the_archive_is_not", async () => {
    const found = await read({
      "A/a.jpg": null,
      "A/a.jpg.json": json("a", { trashed: true }),
      "A/b.jpg": null,
      "A/b.jpg.json": json("b", { archived: true }),
      "Papierkorb/c.jpg": null,
    });
    expect(found.items.map((i) => [i.name, i.archived])).toEqual([["b.jpg", true]]);
    expect(found.lines.filter((l) => l.outcome === "trash")).toHaveLength(2);
  });

  it("every_entry_is_accounted_for_once", async () => {
    const files = {
      "index.html": null,
      "memories.json": "{}",
      "A/metadata.json": JSON.stringify({ title: "A" }),
      "A/a.jpg": null,
      "A/a.jpg.json": json("a"),
      "A/gone.jpg.json": json("gone"),
      "A/old.wmv": null,
    };
    const found = await read(files);
    expect([...found.items.map((i) => i.source.path), ...found.lines.map((l) => l.path)].sort()).toEqual(
      Object.keys(files).sort(),
    );
    expect(found.items.find((i) => i.name === "old.wmv")?.kind).toBe("other");
  });
});

describe("xmpFor", () => {
  it("writes_details_that_only_fill_gaps", () => {
    const xmp = xmpFor({
      taken: Date.UTC(2009, 6, 1, 12, 6, 40),
      caption: "Tom & <Ann>\u0007\nin Rome",
      place: { latitude: 46.5, longitude: -14.25, altitude: -3.5 },
    });
    const parsed = new DOMParser().parseFromString(xmp ?? "", "text/xml");
    expect(parsed.querySelector("parsererror")).toBeNull();
    const value = (name: string): string | null | undefined => parsed.getElementsByTagName(name)[0]?.textContent;
    expect(value("stube:supplement")).toBe("True");
    expect(value("exif:DateTimeOriginal")).toBe("2009-07-01T12:06:40Z");
    expect(value("exif:GPSLatitude")).toBe("46,30.000000N");
    expect(value("exif:GPSLongitude")).toBe("14,15.000000W");
    expect(value("exif:GPSAltitude")).toBe("350/100");
    expect(value("exif:GPSAltitudeRef")).toBe("1");
    expect(value("dc:description")).toBe("Tom & <Ann> \nin Rome");
  });

  it("says_nothing_without_details", () => {
    expect(xmpFor({ taken: null, caption: "", place: null })).toBeNull();
  });
});
