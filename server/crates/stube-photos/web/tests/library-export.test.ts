import { describe, expect, it } from "vitest";
import {
  readExport,
  xmpFor,
  type LibraryExport,
} from "../src/library-export.ts";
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

const source = (path: string, text = path, part = 0): Source => ({
  path: path.normalize(),
  part,
  size: text.length,
  modified: 0,
  open: () => Promise.resolve(new Blob([text])),
});

const read = (
  files: Readonly<Record<string, string | null>>,
): Promise<LibraryExport> =>
  readExport(
    {
      sources: Object.entries(files).map(([path, text]) =>
        source(path, text ?? path),
      ),
      refused: [],
      unreadable: [],
      missing: [],
    },
    signal,
  );

/** The same for ZIP parts, whose paths may repeat. */
const readParts = (
  ...parts: readonly Readonly<Record<string, string>>[]
): Promise<LibraryExport> =>
  readExport(
    {
      sources: parts.flatMap((files, part) =>
        Object.entries(files).map(([path, text]) => source(path, text, part)),
      ),
      refused: [],
      unreadable: [],
      missing: [],
    },
    signal,
  );

const captions = (found: LibraryExport): Record<string, string | undefined> =>
  Object.fromEntries(
    found.items.map((item) => [item.name, item.details?.caption]),
  );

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
      [`A/${long}.json`]: json(`${long}x.jpg`),
      "A/20190701_101010_HDR_PORTRAIT.jpg": null,
      "A/20190701_101010_HDR_PORTRAIT.jpg.supplemen.json": json("cut"),
      "A/dot.jpg": null,
      "A/dot.jpg..json": json("dot"),
    });
    expect(Object.values(captions(found))).toEqual([
      "About cut",
      `About ${long}x.jpg`,
      "About dot",
    ]);
  });

  it("a_cut_name_needs_the_title_to_agree", async () => {
    const long = "a_very_long_camera_name_that_goes_on_2019_0701";
    // The picture of these details is in a part that is missing.
    const other = await read({
      [`A/${long}x.jpg`]: null,
      [`A/${long}.json`]: json(`${long}y.jpg`, { trashed: true }),
    });
    expect(other.items.map((i) => [i.name, i.note])).toEqual([
      [`${long}x.jpg`, "No details found in the export"],
    ]);
    expect(other.lines[0]?.note).toContain("No picture certainly fits");
    const type = await read({
      [`A/${long}x.png`]: null,
      [`A/${long}.json`]: json(`${long}x.jpg`),
    });
    expect(type.items[0]?.details).toBeNull();
    // Not cut: a short name with a longer title is another picture.
    const short = await read({
      "A/a_name_of_just_about_forty_characters_xyz.jpg": null,
      "A/a_name_of_just_about_forty_characters_xy.json": json(
        "a_name_of_just_about_forty_characters_xyzz.jpg",
      ),
    });
    expect(short.items[0]?.details).toBeNull();
  });

  it("a_cut_title_that_fits_two_names_gives_no_details", async () => {
    const long = "a_very_long_camera_name_that_goes_on_2019_0701x";
    const both = {
      [`A/${long}.jpg`]: null,
      [`A/${long}(1).jpg`]: null,
      [`A/${long.slice(0, 46)}.json`]: json(`${long}, first.jpg`),
      [`A/${long.slice(0, 46)}(1).json`]: json(`${long}, second.jpg`),
    };
    const found = await read(both);
    expect(
      found.items.map((i) => [
        i.details,
        i.note?.includes("may belong to another picture"),
      ]),
    ).toEqual([
      [null, true],
      [null, true],
    ]);
    expect(
      found.lines.every((l) => l.note?.includes("No picture certainly fits")),
    ).toBe(true);
    // The other picture is in a missing part, but its details are here.
    const { [`A/${long}(1).jpg`]: _, ...less } = both;
    expect((await read(less)).items[0]?.details).toBeNull();
    // A name that is whole decides, and what is left then fits only one.
    const whole = await read({
      ...both,
      [`A/${long.slice(0, 46)}.json`]: json(`${long}.jpg`),
    });
    expect(
      whole.items.map((i) => [i.name, i.unsure, i.details !== null]),
    ).toEqual([
      [`${long}(1).jpg`, true, true],
      [`${long}.jpg`, false, true],
    ]);
    // Left out because of a mark that may be another picture's: the person should look.
    const gone = await read({
      [`A/${long}.jpg`]: null,
      [`A/${long.slice(0, 46)}.json`]: json(`${long}, first.jpg`, {
        trashed: true,
      }),
    });
    expect(gone.lines.find((l) => l.outcome === "trash")).toMatchObject({
      listed: true,
    });
  });

  it("a_title_may_be_cut_and_have_characters_replaced", async () => {
    const title = "Tom & Ann's “long” holiday: the first day at the lake.jpg";
    const name = "Tom _ Ann_s _long_ holiday_ the first day at th.jpg";
    const found = await read({
      [`A/${name}`]: null,
      [`A/${name.slice(0, 46)}.json`]: json(title),
    });
    expect(found.items[0]?.details?.caption).toBe(`About ${title}`);
    const untitled = await read({
      [`A/${name}`]: null,
      [`A/${name.slice(0, 46)}.json`]: json(""),
    });
    expect(untitled.items[0]?.details).not.toBeNull();
  });

  it("a_name_may_be_cut_by_its_bytes_or_before_its_accents_were_joined", async () => {
    const cut = async (
      name: string,
      jsonFile: string,
      title: string,
    ): Promise<string | undefined> =>
      Object.values(
        captions(
          await read({
            [`A/${name}`]: null,
            [`A/${jsonFile}.json`]: json(title),
          }),
        ),
      )[0];
    const cyrillic = "Отпуск на море с друзьями и собакой.jpg";
    // 46 bytes, 26 characters.
    expect(
      await cut(
        "Отпуск на море с друзьями.jpg",
        "Отпуск на море с друзьями",
        cyrillic,
      ),
    ).toBe(`About ${cyrillic}`);
    const accents = `${"ä".repeat(23)} am See.jpg`;
    expect(
      await cut(
        `${"ä".repeat(23)}.jpg`.normalize("NFD"),
        "ä".repeat(22).normalize("NFD"),
        accents,
      ),
    ).toBe(`About ${accents}`);
    // The JSON name goes on where the picture's ends: that name was not cut, it is another picture.
    expect(
      await cut(
        "Отпуск на море с друзьями.jpg",
        "Отпуск на море с друзьями и соб",
        cyrillic,
      ),
    ).toBeUndefined();
    expect(await cut("Отпуск.jpg", "Отпуск", cyrillic)).toBeUndefined();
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
    expect(found.lines[0]?.note).toContain("No picture certainly fits");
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

  it("an_edited_copy_takes_the_details_of_its_own_original", async () => {
    const both = {
      "A/IMG_1.HEIC": null,
      "A/IMG_1.HEIC.json": json("IMG_1.HEIC"),
      "A/IMG_1.JPG": null,
      "A/IMG_1.JPG.json": json("IMG_1.JPG"),
    };
    expect(
      captions(await read({ ...both, "A/IMG_1-edited.JPG": null }))[
        "IMG_1-edited.JPG"
      ],
    ).toBe("About IMG_1.JPG");
    expect(
      captions(await read({ ...both, "A/IMG_1-edited.png": null }))[
        "IMG_1-edited.png"
      ],
    ).toBeUndefined();
    // A Live Photo's video cannot tell either.
    expect(
      captions(await read({ ...both, "A/IMG_1.MP4": null }))["IMG_1.MP4"],
    ).toBeUndefined();
    // Its own original has no details; the other one's are not its own.
    const { "A/IMG_1.JPG.json": _, ...less } = both;
    expect(
      captions(await read({ ...less, "A/IMG_1-edited.JPG": null }))[
        "IMG_1-edited.JPG"
      ],
    ).toBeUndefined();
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
    // Each file is named as well, also one that no picture needs.
    const lines = (
      await read({
        "A/a.jpg": null,
        "A/a.jpg.json": "{",
        "A/metadata.json": "",
      })
    ).lines;
    expect(lines.map((l) => [l.note, l.listed])).toEqual([
      ["This file could not be read", true],
      ["This file could not be read", true],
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
    expect(found.albums.map((a) => a.title)).toEqual([
      "Garden",
      "Holiday: Rome",
      "Holiday: Rome (2)",
      "Summer 2019",
    ]);
  });
});

describe("parts", () => {
  it("one_path_in_two_parts_is_one_picture", async () => {
    const found = await readParts(
      {
        "A/a.jpg": "same",
        "A/a.jpg.json": json("a", { trashed: true }),
        "A/b.jpg": "b",
      },
      { "A/a.jpg": "same", "A/b.jpg": "b", "A/b.jpg.json": json("b") },
    );
    expect(found.items.map((i) => [i.name, i.details?.caption])).toEqual([
      ["b.jpg", "About b"],
      ["b.jpg", "About b"],
    ]);
    expect(found.lines.filter((l) => l.outcome === "trash")).toHaveLength(2);
    expect(found.items.length + found.lines.length).toBe(6);
  });

  it("details_repeated_in_two_parts_keep_the_trash_mark", async () => {
    const found = await readParts(
      { "A/a.jpg": "same", "A/a.jpg.json": json("a") },
      { "A/a.jpg.json": json("a", { trashed: true }) },
    );
    expect(found.items).toEqual([]);
    expect(found.lines.map((l) => [l.outcome, l.note])).toEqual([
      ["trash", "In the trash of the export"],
      ["details", null],
      ["details", null],
    ]);
  });

  it("different_pictures_at_one_path_keep_their_own_details", async () => {
    const found = await readParts(
      { "A/a.jpg": "one", "A/a.jpg.json": json("first", { trashed: true }) },
      { "A/a.jpg": "another", "A/a.jpg.json": json("second") },
    );
    expect(found.items.map((i) => [i.source.part, i.details?.caption])).toEqual(
      [[1, "About second"]],
    );
    expect(found.lines.map((l) => l.outcome).sort()).toEqual([
      "details",
      "details",
      "trash",
    ]);
  });

  it("an_album_keeps_its_title_without_the_other_part", async () => {
    const album = {
      "T/Holiday/a.jpg": "a",
      "T/Holiday/metadata.json": JSON.stringify({ title: "Holiday" }),
    };
    const twin = {
      "T/Holiday(1)/b.jpg": "b",
      "T/Holiday(1)/metadata.json": JSON.stringify({ title: "Holiday" }),
    };
    const titles = async (
      ...parts: Record<string, string>[]
    ): Promise<Record<string, string>> =>
      Object.fromEntries(
        (await readParts(...parts)).albums.map((a) => [a.folder, a.title]),
      );
    expect(await titles(album, twin)).toEqual({
      "T/Holiday": "Holiday",
      "T/Holiday(1)": "Holiday (2)",
    });
    expect(await titles(twin)).toEqual({ "T/Holiday(1)": "Holiday (2)" });
    expect(await titles(album)).toEqual({ "T/Holiday": "Holiday" });
  });
});

describe("everything else", () => {
  it("what_a_mac_adds_is_left_out", async () => {
    const found = await read({
      "A/a.jpg": null,
      "A/._a.jpg": null,
      "__MACOSX/A/._a.jpg": null,
      "__MACOSX/A/b.jpg": null,
      "__MACOSX/A/a.jpg.json": json("a"),
    });
    expect(found.items.map((i) => i.source.path)).toEqual(["A/a.jpg"]);
    expect(found.lines.map((l) => [l.outcome, l.note, l.listed])).toEqual(
      Array(4).fill(["other", "Made by a Mac for its own use", false]),
    );
    expect(found.albums.map((a) => a.folder)).toEqual(["A"]);
  });

  it("trash_is_left_out_and_the_archive_is_not", async () => {
    const found = await read({
      "A/a.jpg": null,
      "A/a.jpg.json": json("a", { trashed: true }),
      "A/b.jpg": null,
      "A/b.jpg.json": json("b", { archived: true }),
      "Papierkorb/c.jpg": null,
    });
    expect(found.items.map((i) => [i.name, i.archived])).toEqual([
      ["b.jpg", true],
    ]);
    expect(found.lines.filter((l) => l.outcome === "trash")).toHaveLength(2);
  });

  it("what_shares_the_name_of_a_trashed_picture_is_named", async () => {
    const found = await read({
      "A/IMG_1.HEIC": null,
      "A/IMG_1.HEIC.json": json("IMG_1.HEIC", { trashed: true }),
      "A/IMG_1.MP4": null,
      "A/IMG_1-edited.HEIC": null,
    });
    expect(found.items).toEqual([]);
    const trash = found.lines.filter((l) => l.outcome === "trash");
    expect(trash.filter((l) => l.listed).map((l) => [l.path, l.note])).toEqual([
      [
        "A/IMG_1-edited.HEIC",
        "Left out because IMG_1.HEIC is in the trash of the export",
      ],
      [
        "A/IMG_1.MP4",
        "Left out because IMG_1.HEIC is in the trash of the export",
      ],
    ]);
  });

  it("everything_left_out_has_a_reason_and_unknown_types_are_listed", async () => {
    const found = await read({
      "index.html": null,
      "memories.json": "{}",
      "A/scan.xcf": null,
      "A/a.jpg.xmp": null,
    });
    expect(
      Object.fromEntries(found.lines.map((l) => [l.path, [l.note, l.listed]])),
    ).toEqual({
      "index.html": ["Not a picture or video", false],
      "memories.json": ["Describes no picture", false],
      "A/scan.xcf": ["Stube does not know this type", true],
      "A/a.jpg.xmp": ["Stube does not know this type", true],
    });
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
    expect(
      [
        ...found.items.map((i) => i.source.path),
        ...found.lines.map((l) => l.path),
      ].sort(),
    ).toEqual(Object.keys(files).sort());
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
    const value = (name: string): string | null | undefined =>
      parsed.getElementsByTagName(name)[0]?.textContent;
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
