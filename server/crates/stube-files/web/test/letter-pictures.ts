/** Synthetic JPEG files for the letter tests: real structure, made-up values, no real picture data. */

const ascii = (text: string): number[] =>
  Array.from(text, (c) => c.charCodeAt(0));
export const segment = (
  marker: number,
  payload: readonly number[],
): number[] => [
  0xff,
  marker,
  (payload.length + 2) >> 8,
  (payload.length + 2) & 0xff,
  ...payload,
];

/** An Exif segment with an orientation, and the values a camera adds. */
export const exif = (orientation: number, values = ""): number[] =>
  segment(0xe1, [
    ...ascii("Exif\0\0MM"),
    ...[0, 42, 0, 0, 0, 8, 0, 1],
    ...[0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, orientation, 0, 0, 0, 0, 0, 0],
    ...ascii(values),
  ]);

/** An ICC profile for RGB, as much of it as a reader looks at. */
export const PROFILE = [
  ...new Array<number>(16).fill(1),
  ...ascii("RGB "),
  ...new Array<number>(108).fill(2),
];
export const icc = (part = 1, parts = 1, profile = PROFILE): number[] =>
  segment(0xe2, [...ascii("ICC_PROFILE\0"), part, parts, ...profile]);
export const named = (marker: number, text: string): number[] =>
  segment(marker, ascii(text));

const SIZE = [0, 40, 0, 30];
/** A picture 30 wide and 40 high. `scan` stands for its data, with a stuffed FF and a restart. */
export function jpeg({
  extra = [] as number[],
  scan = [1, 2, 0xff, 0, 3, 0xff, 0xd0, 4],
  after = [] as number[],
  frame = [8, ...SIZE, 3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1],
  end = [0xff, 0xd9],
} = {}): Uint8Array<ArrayBuffer> {
  return new Uint8Array([
    ...[0xff, 0xd8],
    ...extra,
    ...segment(0xdb, [0, ...new Array<number>(64).fill(9)]),
    ...segment(0xc0, frame),
    ...segment(0xc4, [0, ...new Array<number>(16).fill(0), 5]),
    ...segment(0xda, [3, 1, 0, 2, 0x11, 3, 0x11, 0, 63, 0]),
    ...scan,
    ...end,
    ...after,
  ]);
}

export const picture = (
  name: string,
  bytes: Uint8Array<ArrayBuffer>,
  type = "image/jpeg",
): File => new File([bytes], name, { type });
