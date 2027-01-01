import { expect, it } from "vitest";
import { texts as german } from "../src/texts/de.ts";
import { texts as formal } from "../src/texts/de-formal.ts";
import { files } from "../src/texts/files-en.ts";
import { frame } from "../src/texts/frame-en.ts";
import { handed } from "../src/texts/handed-en.ts";

it.each([
  ["en", { files, frame, handed }],
  ["de", german],
  ["de-x-formal", formal],
])(
  "buttons_in_%s_are_named_with_the_words_they_show",
  (_, { files: { columns, sortBy }, frame: w, handed: h }) => {
    const pairs = [
      [columns.name, sortBy.name],
      [columns.modified, sortBy.modified],
      [columns.size, sortBy.size],
      [w.tryAgain, h.save.tryNamed("scan.pdf")],
    ] as const;
    expect(
      pairs.filter(
        ([shown, name]) => !name.toLowerCase().includes(shown.toLowerCase()),
      ),
    ).toEqual([]);
  },
);
