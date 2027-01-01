/**
 * One PDF from the pictures of a letter, a page each (household-paperwork design D2). It is made
 * on the device, so that what a camera writes beside a picture never leaves it.
 */

export interface Page {
  /** The picture as chosen, to show it. */
  readonly file: File;
  /** The picture alone, as JPEG. */
  readonly jpeg: Blob;
  readonly width: number;
  readonly height: number;
  readonly grey: boolean;
  /** Degrees to turn it clockwise. */
  readonly turn: number;
  readonly profile: Uint8Array<ArrayBuffer> | undefined;
}

/** What the server reads of one scan. */
export const PAGE_LIMIT = 30;
export const BYTE_LIMIT = 100 * 1024 * 1024;

/** The longer side of A4 in points, and in pixels at the 300 dpi the server reads. */
const A4 = 842;
const A4_PIXELS = 3508;
/** Quarter turns by Exif orientation; the mirrored ones are drawn anew. */
const TURNS: Readonly<Record<number, number>> = { 1: 0, 3: 180, 6: 90, 8: 270 };

const latin = (bytes: Uint8Array): string => String.fromCharCode(...bytes);

/** Whether FF and `next` belong to the picture's data: a stuffed FF or a restart. */
const isData = (next: number | undefined): boolean =>
  next === 0 || (next !== undefined && next >= 0xd0 && next <= 0xd7);

/** The orientation an Exif segment states; 1 when it states none. */
function orientationOf(payload: Uint8Array): number {
  const tiff = payload.subarray(6);
  const view = new DataView(tiff.buffer, tiff.byteOffset, tiff.byteLength);
  try {
    const little = view.getUint16(0) === 0x4949;
    const directory = view.getUint32(4, little);
    const count = view.getUint16(directory, little);
    for (let i = 0; i < count; i += 1) {
      const entry = directory + 2 + i * 12;
      if (view.getUint16(entry, little) === 0x0112)
        return view.getUint16(entry + 8, little);
    }
  } catch (error) {
    if (!(error instanceof RangeError)) throw error;
  }
  return 1;
}

/** The profile in `parts`, when all are there and it describes the picture's own colours. */
function profileOf(
  parts: readonly Uint8Array[],
  grey: boolean,
): Uint8Array<ArrayBuffer> | undefined {
  const sorted = [...parts].sort((a, b) => (a[0] ?? 0) - (b[0] ?? 0));
  if (
    sorted.length === 0 ||
    sorted.some((part, i) => part[0] !== i + 1 || part[1] !== sorted.length)
  )
    return undefined;
  const profile = new Uint8Array(
    sorted.flatMap((part) => [...part.subarray(2)]),
  );
  return latin(profile.subarray(16, 20)) === (grey ? "GRAY" : "RGB ")
    ? profile
    : undefined;
}

/**
 * The first picture in `bytes` with only what draws it: everything else a file holds is left out,
 * known or not. Null when its parts cannot be followed to its end, or a PDF could not show it.
 */
function pictureIn(bytes: Uint8Array<ArrayBuffer>): Omit<Page, "file"> | null {
  if (bytes[0] !== 0xff || bytes[1] !== 0xd8) return null;
  const kept: Uint8Array<ArrayBuffer>[] = [bytes.subarray(0, 2)];
  const profile: Uint8Array[] = [];
  let size: { width: number; height: number; grey: boolean } | undefined;
  let turn: number | undefined;
  let scanned = false;
  let at = 2;
  while (at < bytes.length) {
    if (bytes[at] !== 0xff) return null;
    while (bytes[at + 1] === 0xff) at += 1;
    const marker = bytes[at + 1];
    if (marker === undefined) return null;
    if (marker === 0xd9) {
      if (!size || !scanned) return null;
      kept.push(bytes.subarray(at, at + 2));
      return {
        ...size,
        turn: turn ?? 0,
        jpeg: new Blob(kept),
        profile: profileOf(profile, size.grey),
      };
    }
    const length = ((bytes[at + 2] ?? 0) << 8) | (bytes[at + 3] ?? 0);
    const end = at + 2 + length;
    if (length < 2 || end > bytes.length) return null;
    const payload = bytes.subarray(at + 4, end);
    switch (marker) {
      // The frame: a plain, extended or progressive picture of 8 bits, in grey or three colours.
      case 0xc0:
      case 0xc1:
      case 0xc2: {
        const [bits = 0, h1 = 0, h0 = 0, w1 = 0, w0 = 0, colours = 0] = payload;
        const [width, height] = [(w1 << 8) | w0, (h1 << 8) | h0];
        if (
          size ||
          bits !== 8 ||
          !width ||
          !height ||
          (colours !== 1 && colours !== 3)
        )
          return null;
        size = { width, height, grey: colours === 1 };
        kept.push(bytes.subarray(at, end));
        break;
      }
      // Tables, and how often the data restarts.
      case 0xc4:
      case 0xcc:
      case 0xdb:
      case 0xdd:
        kept.push(bytes.subarray(at, end));
        break;
      case 0xda: {
        // The data runs on up to the next marker.
        let stop = end;
        while (
          stop < bytes.length &&
          (bytes[stop] !== 0xff || isData(bytes[stop + 1]))
        )
          stop += 1;
        kept.push(bytes.subarray(at, stop));
        scanned = true;
        at = stop;
        continue;
      }
      default: {
        if (marker !== 0xfe && (marker < 0xe0 || marker > 0xef)) return null;
        const name = latin(payload.subarray(0, 12));
        if (
          marker === 0xe1 &&
          name.startsWith("Exif\0\0") &&
          turn === undefined
        ) {
          turn = TURNS[orientationOf(payload)];
          if (turn === undefined) return null;
        } else if (marker === 0xe2 && name === "ICC_PROFILE\0") {
          profile.push(payload.subarray(12));
        } else if (
          marker === 0xee &&
          name.startsWith("Adobe") &&
          payload.length >= 12
        ) {
          // How the colours were stored; 12 bytes, whatever else the segment holds.
          kept.push(
            new Uint8Array([0xff, 0xee, 0, 14]),
            payload.subarray(0, 12),
          );
        }
      }
    }
    at = end;
  }
  return null;
}

/** `file` as the browser shows it, drawn upright on white and no larger than the server reads. */
async function drawn(file: File): Promise<Blob> {
  const bitmap = await createImageBitmap(file);
  try {
    const scale = Math.min(
      1,
      A4_PIXELS / Math.max(bitmap.width, bitmap.height),
    );
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(bitmap.width * scale));
    canvas.height = Math.max(1, Math.round(bitmap.height * scale));
    const context = canvas.getContext("2d");
    if (!context) throw new Error("no canvas");
    context.fillStyle = "white";
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    return await new Promise((resolve, reject) => {
      canvas.toBlob(
        (blob) => {
          if (blob) resolve(blob);
          else reject(new Error("no picture"));
        },
        "image/jpeg",
        0.9,
      );
    });
  } finally {
    bitmap.close();
  }
}

const bytesOf = async (blob: Blob) => new Uint8Array(await blob.arrayBuffer());

/** The pages `files` make, in order, and the names of those that show no picture here. */
export async function readPages(
  files: readonly File[],
  draw: (file: File) => Promise<Blob> = drawn,
): Promise<{ pages: Page[]; unread: string[] }> {
  const pages: Page[] = [];
  const unread: string[] = [];
  // One at a time: a phone's memory does not hold many camera pictures at once.
  for (const file of files) {
    try {
      const found =
        pictureIn(await bytesOf(file)) ??
        pictureIn(await bytesOf(await draw(file)));
      if (!found) throw new Error("no picture");
      pages.push({ ...found, file });
    } catch {
      unread.push(file.name);
    }
  }
  return { pages, unread };
}

/** `pages` as one PDF. It says nothing about who made it, when or with what. */
export function letterPdf(pages: readonly Page[]): Blob {
  const parts: BlobPart[] = [];
  const offsets: number[] = [];
  let length = 0;
  const write = (part: string | Uint8Array<ArrayBuffer> | Blob): void => {
    parts.push(part);
    length += part instanceof Blob ? part.size : part.length;
  };
  /** Writes object `id`, with `stream` as its content. */
  const object = (
    id: number,
    entries: string,
    stream?: string | Uint8Array<ArrayBuffer> | Blob,
  ): void => {
    offsets[id] = length;
    if (stream === undefined) {
      write(`${String(id)} 0 obj\n<<${entries}>>\nendobj\n`);
      return;
    }
    const size = stream instanceof Blob ? stream.size : stream.length;
    write(
      `${String(id)} 0 obj\n<<${entries}/Length ${String(size)}>>\nstream\n`,
    );
    write(stream);
    write("\nendstream\nendobj\n");
  };
  // Four objects a page, after the two that hold the document together.
  const first = (page: number): number => 3 + page * 4;

  write("%PDF-1.4\n");
  object(1, "/Type /Catalog /Pages 2 0 R");
  const kids = pages.map((_, i) => `${String(first(i))} 0 R`).join(" ");
  object(2, `/Type /Pages /Count ${String(pages.length)} /Kids [${kids}]`);
  pages.forEach((page, i) => {
    const id = first(i);
    const scale = A4 / Math.max(page.width, page.height);
    const [w, h] = [page.width, page.height].map((side) =>
      String(Math.round(side * scale * 100) / 100),
    );
    const box = `${w ?? ""} ${h ?? ""}`;
    const colours = page.grey ? "/DeviceGray" : "/DeviceRGB";
    object(
      id,
      `/Type /Page /Parent 2 0 R /MediaBox [0 0 ${box}] /Rotate ${String(page.turn)} ` +
        `/Contents ${String(id + 1)} 0 R /Resources <</XObject <</P ${String(id + 2)} 0 R>>>>`,
    );
    object(id + 1, "", `q ${w ?? ""} 0 0 ${h ?? ""} 0 0 cm /P Do Q`);
    object(
      id + 2,
      `/Type /XObject /Subtype /Image /Width ${String(page.width)} /Height ${String(page.height)} ` +
        `/BitsPerComponent 8 /Filter /DCTDecode ` +
        `/ColorSpace ${page.profile ? `[/ICCBased ${String(id + 3)} 0 R]` : colours}`,
      page.jpeg,
    );
    object(
      id + 3,
      `/N ${page.grey ? "1" : "3"} /Alternate ${colours}`,
      page.profile ?? "",
    );
  });
  const table = length;
  const count = String(offsets.length);
  write(`xref\n0 ${count}\n0000000000 65535 f \n`);
  for (const offset of offsets.slice(1))
    write(`${String(offset).padStart(10, "0")} 00000 n \n`);
  write(
    `trailer\n<</Size ${count} /Root 1 0 R>>\nstartxref\n${String(table)}\n%%EOF\n`,
  );
  return new Blob(parts, { type: "application/pdf" });
}
