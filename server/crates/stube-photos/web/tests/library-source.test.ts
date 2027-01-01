import { expect, it } from "vitest";
import { missingParts, readSelection } from "../src/library-source.ts";
import { picked } from "./library-server.ts";

const signal = new AbortController().signal;

it.each([
  "crdownload",
  "part",
  "download",
  "tgz",
  "tar",
  "tar.gz",
  "7z",
  "RAR",
])(
  "an_unfinished_download_or_another_archive_is_a_part_nobody_read (%s)",
  async (extension) => {
    const name = `Export-002.${extension}`;
    const { sources, refused, unreadable } = await readSelection(
      [picked("A/a.jpg"), new File(["x"], name)],
      signal,
    );
    expect(sources.map((s) => s.path)).toEqual(["A/a.jpg"]);
    expect(unreadable).toEqual([name]);
    expect(refused).toEqual([
      {
        path: name,
        reason: /download|part$/.test(extension)
          ? "This download is not finished"
          : "Stube reads only ZIP files",
      },
    ]);
  },
);

it("gaps_in_part_numbers_are_named", () => {
  const cases: [string[], string[]][] = [
    [
      ["Export-001.zip", "Export-004.zip"],
      ["Export-002.zip", "Export-003.zip"],
    ],
    [["Export-002.zip"], ["Export-001.zip"]],
    [["Export-1-001.zip", "Export-2-001.zip"], []],
    // An unfinished download is known by its name; a second download of a part is that part.
    [["Export-001 (1).zip", "Export-002.zip.crdownload", "Export-003.zip"], []],
    [
      ["photos part 1 of 3.zip", "photos part 2 of 3.zip"],
      ["photos part 3 of 3.zip"],
    ],
    [["Export-3.zip", "Export-1.zip"], ["Export-2.zip"]],
    // Numbers that count no parts.
    [
      [
        "Trip-12.zip",
        "Export-20240101.zip",
        "Summer 2019.zip",
        "a.jpg",
        "IMG-009.jpg",
      ],
      [],
    ],
  ];
  for (const [names, missing] of cases)
    expect(missingParts(names), names.join()).toEqual(missing);
});
