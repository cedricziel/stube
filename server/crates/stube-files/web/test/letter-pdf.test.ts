import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { expect, it, vi } from "vitest";
import { letterPdf, readPages } from "../src/letter-pdf.ts";
import {
  PROFILE,
  exif,
  icc,
  jpeg,
  named,
  picture,
  segment,
} from "./letter-pictures.ts";

const text = (bytes: Uint8Array): string =>
  Array.from(bytes, (byte) => String.fromCharCode(byte)).join("");
const never = () => Promise.reject(new Error("not asked"));

async function pdfOf(...pictures: Uint8Array<ArrayBuffer>[]): Promise<string> {
  const { pages, unread } = await readPages(
    pictures.map((bytes, i) => picture(`page ${String(i)}.jpg`, bytes)),
    never,
  );
  expect(unread).toEqual([]);
  return text(new Uint8Array(await letterPdf(pages).arrayBuffer()));
}

it("each_picture_is_a_page_in_order", async () => {
  const pdf = await pdfOf(
    jpeg({ scan: [11, 11, 11] }),
    jpeg({ scan: [22, 22, 22] }),
  );

  expect(pdf.startsWith("%PDF-1.")).toBe(true);
  expect(pdf).toContain("/Count 2");
  expect(pdf.indexOf("\x0b\x0b\x0b")).toBeLessThan(pdf.indexOf("\x16\x16\x16"));
  // The longer side is that of A4.
  expect(pdf.match(/\/MediaBox \[0 0 631\.5 842\]/g)).toHaveLength(2);
  // A reader finds every object where the table says it starts.
  const start = Number(/startxref\n(\d+)/.exec(pdf)?.[1]);
  const offsets = [...pdf.slice(start).matchAll(/(\d{10}) 00000 n /g)].map(
    (m) => Number(m[1]),
  );
  expect(offsets.length).toBeGreaterThan(6);
  offsets.forEach((at, i) => {
    expect(pdf.slice(at).startsWith(`${String(i + 1)} 0 obj`)).toBe(true);
  });
});

it("a_jpeg_keeps_its_picture_data", async () => {
  const plain = text(jpeg());
  expect(await pdfOf(jpeg({ extra: exif(1, "Camera") }))).toContain(
    `stream\n${plain}\nendstream`,
  );
  // The marker that says how the colours were stored stays, without what follows it.
  const marker = named(0xee, "Adobe\0d\0\0\0\0\x01");
  const pdf = await pdfOf(
    jpeg({ extra: named(0xee, "Adobe\0d\0\0\0\0\x01Serial 4711") }),
  );
  expect(pdf).toContain(text(jpeg({ extra: marker })));
  expect(pdf).not.toContain("4711");
});

it("the_place_and_camera_are_left_out", async () => {
  const planted = {
    exif: "GPS 52.1234",
    xmp: "http://ns.adobe.com/xap/1.0/\0<x>Lindenweg</x>",
    iptc: "Photoshop 3.0\0Beispielstadt",
    maker: "MakerCam 9000",
    comment: "taken by Erika",
    small: "JFXX\0small picture",
    screens: "MPF\0next picture",
    second: "Second place 48.9",
  };
  const pdf = await pdfOf(
    jpeg({
      extra: [
        ...named(0xe0, planted.small),
        ...exif(1, planted.exif),
        ...named(0xe1, planted.xmp),
        ...named(0xed, planted.iptc),
        ...named(0xe5, planted.maker),
        ...named(0xe2, planted.screens),
        ...named(0xfe, planted.comment),
      ],
      after: [
        ...jpeg({ extra: exif(1, planted.second) }),
        ...named(0xfe, "Trailer 4711"),
      ],
    }),
  );
  for (const value of [
    ...Object.values(planted),
    "Trailer 4711",
    "Exif",
    "page 0",
  ])
    expect(pdf).not.toContain(value);
});

it("a comment between two scans of one picture is left out", async () => {
  const pdf = await pdfOf(
    jpeg({
      scan: [
        1,
        ...named(0xfe, "Between 4711"),
        ...segment(0xda, [1, 1, 0, 0, 63, 0]),
        2,
      ],
    }),
  );
  expect(pdf).not.toContain("4711");
  expect(pdf).toContain(
    text(
      new Uint8Array([1, ...segment(0xda, [1, 1, 0, 0, 63, 0]), 2, 0xff, 0xd9]),
    ),
  );
});

it("the_colour_profile_stays", async () => {
  const [first, second] = [PROFILE.slice(0, 50), PROFILE.slice(50)];
  const pdf = await pdfOf(
    jpeg({ extra: [...icc(2, 2, second), ...icc(1, 2, first)] }),
  );
  expect(pdf).toContain(`stream\n${text(new Uint8Array(PROFILE))}\nendstream`);
  expect(pdf).toMatch(/\/ColorSpace \[\/ICCBased \d+ 0 R\]/);
  // A profile for other colours than the picture's would spoil the page.
  const grey = PROFILE.map((byte, at) => (at === 16 ? 0x47 : byte));
  expect(await pdfOf(jpeg({ extra: icc(1, 1, grey) }))).toContain(
    "/ColorSpace /DeviceRGB",
  );
});

it("the_pdf_names_no_person_or_device", async () => {
  const pdf = await pdfOf(jpeg());
  for (const word of [
    "/Info",
    "/Author",
    "/Producer",
    "/Creator",
    "/CreationDate",
    "/Metadata",
    "/ID",
    "Stube",
  ])
    expect(pdf).not.toContain(word);
});

it("a_turned_picture_makes_a_turned_page", async () => {
  expect(await pdfOf(jpeg({ extra: exif(6) }))).toContain("/Rotate 90");
  expect(await pdfOf(jpeg({ extra: exif(3) }))).toContain("/Rotate 180");
  expect(await pdfOf(jpeg({ extra: exif(8) }))).toContain("/Rotate 270");
  expect(await pdfOf(jpeg({ extra: exif(1) }))).toContain("/Rotate 0");
});

it("a_picture_that_cannot_be_read_is_named_and_the_others_stay", async () => {
  const redrawn = jpeg({ scan: [33, 33, 33] });
  const draw = vi.fn((file: File) =>
    file.name === "broken.heic"
      ? Promise.reject(new Error("no"))
      : Promise.resolve(new Blob([redrawn])),
  );
  const { pages, unread } = await readPages(
    [
      picture("broken.heic", new Uint8Array([1, 2]), "image/heic"),
      picture("good.jpg", jpeg()),
      picture("page.png", new Uint8Array([3]), "image/png"),
    ],
    draw,
  );
  expect(unread).toEqual(["broken.heic"]);
  expect(pages.map((page) => page.file.name)).toEqual(["good.jpg", "page.png"]);
  expect(draw).toHaveBeenCalledTimes(2);
});

it.each([
  ["has no end", jpeg({ end: [] })],
  ["has stray bytes between its segments", jpeg({ extra: [1, 2, 3] })],
  [
    "has a segment that runs over the end",
    jpeg({ extra: [0xff, 0xe1, 0xff, 0xff] }),
  ],
  ["has a marker nobody knows", jpeg({ extra: named(0xf3, "secret") })],
  ["is mirrored", jpeg({ extra: exif(2) })],
  [
    "has four inks",
    jpeg({
      frame: [
        8, 0, 40, 0, 30, 4, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0, 4, 0x11, 0,
      ],
    }),
  ],
])("a JPEG that %s is drawn anew", async (_, bytes) => {
  const draw = vi.fn(() =>
    Promise.resolve(new Blob([jpeg({ scan: [33, 33, 33] })])),
  );
  const { pages } = await readPages([picture("odd.jpg", bytes)], draw);
  expect(draw).toHaveBeenCalledOnce();
  expect(text(new Uint8Array(await letterPdf(pages).arrayBuffer()))).toContain(
    "!!!",
  );
});

it("the server's test letter is what this code makes", async () => {
  // `tests/scan_text.rs` reads this PDF, so it has to be the PDF that people upload.
  const kept = resolve(
    import.meta.dirname,
    "../../testdata/pdf/letter-photos.pdf",
  );
  const taken = process.env["LETTER_PHOTOS"];
  if (taken) {
    const photos = readdirSync(taken)
      .sort()
      .map((name) => new Uint8Array(readFileSync(join(taken, name))));
    writeFileSync(kept, await pdfOf(...photos), "latin1");
  }
  const pdf = readFileSync(kept, "latin1");
  const photos = [
    ...pdf.matchAll(/DCTDecode[^>]*\/Length (\d+)>>\nstream\n/g),
  ].map((found) => {
    const start = found.index + found[0].length;
    return new Uint8Array(
      Buffer.from(pdf.slice(start, start + Number(found[1])), "latin1"),
    );
  });
  expect(photos).toHaveLength(3);
  expect((await pdfOf(...photos)) === pdf).toBe(true);
});
