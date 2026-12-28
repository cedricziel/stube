/**
 * What an exported library holds: its pictures with the details from their JSON files, its albums,
 * and one line for everything else (change `photos-library-import`, design D3 to D5).
 */
import { MAX_TITLE } from "./albums.ts";
import type { Selection, Source } from "./library-source.ts";
import { accepted } from "./upload-destination.ts";

export interface Place {
  readonly latitude: number;
  readonly longitude: number;
  readonly altitude: number;
}

export interface Details {
  /** Milliseconds since 1970. */
  readonly taken: number | null;
  readonly caption: string;
  readonly place: Place | null;
}

export interface ExportItem {
  readonly source: Source;
  readonly name: string;
  /** The folder it lies in, as a path in the export. */
  readonly folder: string;
  /** "other" is a picture or video Photos cannot show: it is kept in Files. */
  readonly kind: "photo" | "video" | "other";
  /** Only where the name alone would mislead the server. */
  readonly mediaType: string | null;
  readonly details: Details | null;
  readonly archived: boolean;
  /** Why it needs attention. */
  readonly note: string | null;
}

export interface ExportAlbum {
  readonly folder: string;
  readonly title: string;
}

/** An entry that is not imported itself. */
export interface Line {
  readonly path: string;
  readonly outcome: "details" | "trash" | "other" | "refused";
  readonly note: string | null;
}

export interface LibraryExport {
  readonly items: readonly ExportItem[];
  readonly albums: readonly ExportAlbum[];
  readonly lines: readonly Line[];
}

const MAX_JSON = 1024 * 1024;
/** Exports cut names at 46 characters or a little more. */
const CUT = 40;
const SUPPLEMENT = "supplemental-metadata";
const EDITED =
  "edited bearbeitet modifié modifiée editado editada modificato modificata bewerkt edytowane redigerad redigeret redigert muokattu upraveno 編集済み 已修改 수정됨".split(
    " ",
  );
const VIDEO = /\.(?:mp4|mov|mkv|webm|3gp|avi|m4v|mp|mpg|mpeg|wmv|mts|m2ts|flv|vob|asf|3g2|divx)$/i;
const OTHER_PHOTO = /\.(?:bmp|jp2|jxl|psd|svg|ico|srw|pef|x3f|nrw|raw|jfif|jpe)$/i;
/** MP4 under another name. */
const MP4 = /\.(?:m4v|mp)$/i;
const NO_DETAILS = "No details found in the export";
const BROKEN = "Its details could not be read";
const NO_PICTURE = "No picture for these details. A part of the export may be missing.";

const YEAR_ALBUM =
  /^(?:(?:photos from|photos de|photos du|fotos von|fotos aus|fotos de|fotos del|foto del|foto dal|foto['’]s uit|zdjęcia z|foton från|bilder från|bilder fra|billeder fra|kuvat vuodelta|fotky z) (?:19|20)\d\d|(?:19|20)\d\d\s?年の写真)$/i;
const YEAR = /^(?:19|20)\d\d(?!\d)|(?<!\d)(?:19|20)\d\d$/;
const ARCHIVE = new Set("archive archives archiv archivo archivio archief arquivo arkiv アーカイブ".split(" "));
const TRASH = new Set(
  "trash bin papierkorb corbeille papelera cestino prullenbak lixeira lixo kosz papperskorg papirkurv papirkurven ゴミ箱".split(
    " ",
  ),
);

const split = (path: string): [folder: string, name: string] => {
  const at = path.lastIndexOf("/");
  return at < 0 ? ["", path] : [path.slice(0, at), path.slice(at + 1)];
};
const byPath = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0);

function byFolder<T extends { readonly folder: string }>(all: readonly T[]) {
  const found = new Map<string, T[]>();
  for (const one of all) {
    const list = found.get(one.folder);
    if (list) list.push(one);
    else found.set(one.folder, [one]);
  }
  return found;
}

const record = (value: unknown): Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value) ? (value as Record<string, unknown>) : {};
const text = (value: unknown): string => (typeof value === "string" ? value.normalize() : "");

function place(...candidates: readonly unknown[]): Place | null {
  for (const candidate of candidates) {
    const { latitude, longitude, altitude } = record(candidate);
    if (
      typeof latitude === "number" &&
      typeof longitude === "number" &&
      Math.abs(latitude) <= 90 &&
      Math.abs(longitude) <= 180 &&
      (latitude !== 0 || longitude !== 0)
    )
      return {
        latitude,
        longitude,
        altitude: typeof altitude === "number" && Number.isFinite(altitude) ? altitude : 0,
      };
  }
  return null;
}

function time(value: unknown): number | null {
  const { timestamp } = record(value);
  if (typeof timestamp !== "string" || !/^-?\d{1,12}$/.test(timestamp)) return null;
  const taken = Number(timestamp) * 1000;
  // Before the first photograph, or a hundred years ahead, is no date.
  return taken > Date.UTC(1820, 0) && taken < Date.UTC(2130, 0) ? taken : null;
}

interface Json {
  readonly source: Source;
  readonly folder: string;
  readonly name: string;
  readonly kind: "picture" | "folder" | "broken" | "none";
  readonly title: string;
  readonly details: Details | null;
  readonly trashed: boolean;
  readonly archived: boolean;
}

async function readJson(source: Source, signal: AbortSignal): Promise<Json> {
  const [folder, name] = split(source.path);
  const base = {
    source,
    folder,
    name,
    title: "",
    details: null,
    trashed: false,
    archived: false,
  };
  let value: Record<string, unknown>;
  try {
    if (source.size > MAX_JSON) return { ...base, kind: "broken" };
    value = record(JSON.parse(await (await source.open(signal)).text()));
  } catch {
    signal.throwIfAborted();
    return { ...base, kind: "broken" };
  }
  const title = text(value["title"]);
  if (!("photoTakenTime" in value)) return { ...base, title, kind: "title" in value ? "folder" : "none" };
  return {
    ...base,
    title,
    kind: "picture",
    details: {
      taken: time(value["photoTakenTime"]),
      caption: text(value["description"]).trim(),
      place: place(value["geoData"], value["geoDataExif"]),
    },
    trashed: value["trashed"] === true,
    archived: value["archived"] === true,
  };
}

interface Name {
  /** The name without its counter: `IMG_1.JPG` for `IMG_1(2).JPG`. */
  readonly plain: string;
  /** `plain` without its extension. */
  readonly stem: string;
  readonly counter: string;
}

function nameOf(name: string): Name {
  const dot = name.lastIndexOf(".");
  const stem = dot > 0 ? name.slice(0, dot) : name;
  const extension = dot > 0 ? name.slice(dot) : "";
  const counted = /^(.+)\((\d+)\)$/.exec(stem);
  const plain = counted?.[1] ?? stem;
  return { plain: plain + extension, stem: plain, counter: counted?.[2] ?? "" };
}

/** The picture a JSON file names, as far as its own name says. */
function jsonName(name: string): {
  whole: string;
  plain: string;
  counter: string;
} {
  const whole = name.replace(/\.json$/i, "");
  const counted = /^(.+)\((\d+)\)$/.exec(whole);
  let plain = counted?.[1] ?? whole;
  const dot = plain.lastIndexOf(".");
  if (dot > 0 && SUPPLEMENT.startsWith(plain.slice(dot + 1))) plain = plain.slice(0, dot);
  return { whole, plain, counter: counted?.[2] ?? "" };
}

interface Media {
  readonly source: Source;
  readonly name: string;
  readonly folder: string;
  readonly kind: ExportItem["kind"];
  readonly video: boolean;
  readonly parts: Name;
  json: Json | null;
}

const key = (name: string, counter: string): string => `${counter}/${name}`;

/** Gives every picture of one folder its JSON file, where that is certain. */
function match(media: readonly Media[], jsons: readonly Json[]): void {
  const full = new Map(media.map((m) => [m.name, m]));
  const plain = new Map(media.map((m) => [key(m.parts.plain, m.parts.counter), m]));
  const cut = new Map<string, Media[]>();
  const stems = new Map<string, Media[]>();
  const push = (map: Map<string, Media[]>, at: string, m: Media): void => {
    const list = map.get(at);
    if (list) list.push(m);
    else map.set(at, [m]);
  };
  for (const m of media) {
    push(stems, key(m.parts.stem, m.parts.counter), m);
    if (m.parts.stem.length >= CUT) push(cut, key(m.parts.stem.slice(0, CUT), m.parts.counter), m);
  }
  const later: Json[] = [];
  for (const json of jsons) {
    const named = jsonName(json.name);
    const hit =
      full.get(named.whole) ??
      (named.counter === "" ? full.get(named.plain) : undefined) ??
      plain.get(key(named.plain, named.counter));
    if (!hit) later.push(json);
    else hit.json ??= json;
  }
  for (const json of later) {
    const named = jsonName(json.name);
    if (named.plain.length < CUT) continue;
    let fits = (cut.get(key(named.plain.slice(0, CUT), named.counter)) ?? []).filter(
      (m) => !m.json && (m.parts.plain.startsWith(named.plain) || named.plain.startsWith(m.parts.stem)),
    );
    if (fits.length > 1)
      fits = fits.filter((m) => json.title === m.parts.plain || nameOf(json.title).stem === m.parts.stem);
    const [only] = fits;
    if (only && fits.length === 1) only.json = json;
  }
  for (const m of media) {
    if (m.json) continue;
    const { stem, counter } = m.parts;
    const dash = stem.lastIndexOf("-");
    const tail = stem.slice(dash + 1);
    const edited =
      dash > 0 && EDITED.some((word) => word === tail || (stem.length > CUT && tail !== "" && word.startsWith(tail)));
    const original = edited ? stems.get(key(stem.slice(0, dash), counter))?.find((o) => o.json) : undefined;
    // The video of a Live Photo: `IMG_1.MP4` with `IMG_1.HEIC`, `X.MP` with `X.MP.jpg`.
    const still = m.video
      ? [...(stems.get(key(stem, counter)) ?? []), ...(stems.get(key(m.name, "")) ?? [])].find(
          (o) => !o.video && o.json,
        )
      : undefined;
    m.json = original?.json ?? still?.json ?? null;
  }
}

/** Reads the JSON files and sorts everything out. `onRead` counts the JSON files read. */
export async function readExport(
  selection: Selection,
  signal: AbortSignal,
  onRead: (done: number, total: number) => void = () => undefined,
): Promise<LibraryExport> {
  const lines: Line[] = selection.refused.map(({ path, reason }) => ({
    path,
    outcome: "refused",
    note: reason,
  }));
  const media: Media[] = [];
  const details: Source[] = [];
  for (const source of selection.sources) {
    const [folder, name] = split(source.path);
    const known = accepted({ name, type: "" }) || MP4.test(name);
    const video = VIDEO.test(name);
    if (/\.json$/i.test(name)) details.push(source);
    else if (known || video || OTHER_PHOTO.test(name))
      media.push({
        source,
        name,
        folder,
        kind: !known ? "other" : video ? "video" : "photo",
        video,
        parts: nameOf(name),
        json: null,
      });
    else lines.push({ path: source.path, outcome: "other", note: null });
  }

  const jsons: Json[] = [];
  let next = 0;
  const work = async (): Promise<void> => {
    for (let source; (source = details[next++]);) {
      const json = await readJson(source, signal);
      jsons.push(json);
      onRead(jsons.length, details.length);
    }
  };
  await Promise.all(Array.from({ length: 8 }, work));
  signal.throwIfAborted();
  jsons.sort((a, b) => byPath(a.source.path, b.source.path));
  media.sort((a, b) => byPath(a.source.path, b.source.path));

  const mediaIn = byFolder(media);
  const jsonsIn = byFolder(jsons);
  for (const [folder, held] of mediaIn)
    match(
      held,
      (jsonsIn.get(folder) ?? []).filter((json) => json.kind === "picture" || json.kind === "broken"),
    );

  const inTrash = (folder: string): boolean => {
    const named = jsonsIn.get(folder)?.some((json) => json.kind === "folder") ?? false;
    return !named && TRASH.has(split(folder)[1].toLowerCase());
  };
  const items: ExportItem[] = [];
  for (const m of media) {
    if (m.json?.trashed || inTrash(m.folder)) {
      lines.push({
        path: m.source.path,
        outcome: "trash",
        note: "In the trash",
      });
      continue;
    }
    const note =
      m.kind === "other"
        ? "Photos cannot show this type. It is kept in Files."
        : !m.json
          ? NO_DETAILS
          : m.json.kind === "broken"
            ? BROKEN
            : m.json.details?.taken === null
              ? "The export has no date for it"
              : m.video && (m.json.details?.caption || m.json.details?.place)
                ? "Photos does not show a video’s place or caption from the export yet. They are kept beside it."
                : null;
    items.push({
      source: m.source,
      name: m.name,
      folder: m.folder,
      kind: m.kind,
      mediaType: MP4.test(m.name) ? "video/mp4" : null,
      details: m.json?.details ?? null,
      archived: m.json?.archived ?? false,
      note,
    });
  }

  const used = new Set(media.map((m) => m.json));
  for (const json of jsons)
    lines.push({
      path: json.source.path,
      outcome: json.kind === "none" ? "other" : "details",
      note:
        used.has(json) || json.kind === "folder" || json.kind === "none"
          ? null
          : json.kind === "broken"
            ? "This file could not be read"
            : NO_PICTURE,
    });

  const titles = new Set<string>();
  const albums: ExportAlbum[] = [];
  const folders = [...new Set(items.map((item) => item.folder))].sort(byPath);
  for (const folder of folders) {
    const title = albumTitle(folder, jsonsIn.get(folder) ?? [], folders);
    if (title === null) continue;
    let unique = title;
    for (let n = 2; titles.has(unique); n += 1) unique = `${title} (${String(n)})`;
    titles.add(unique);
    albums.push({ folder, title: unique });
  }
  return { items, albums, lines };
}

/** The title of the album `folder` stands for; null when it is none. */
function albumTitle(folder: string, jsons: readonly Json[], folders: readonly string[]): string | null {
  const name = split(folder)[1];
  const own = jsons.find((json) => json.kind === "folder");
  const stated = own?.title.trim() ?? "";
  const title = (stated === "" ? name : stated)
    .replace(/\p{Cc}/gu, " ")
    .trim()
    // Room for " (2)".
    .slice(0, MAX_TITLE - 10)
    .trim();
  if (title === "" || YEAR_ALBUM.test(title)) return null;
  if (own) return title;
  const lower = name.toLowerCase();
  const container = folders.some((other) => other.startsWith(`${folder}/`));
  return container || YEAR.test(name) || ARCHIVE.has(lower) || TRASH.has(lower) ? null : title;
}

const escape = (value: string): string =>
  value
    // XML allows no other control characters. The space stays when a reader drops the line break.
    .replace(/\r?\n/g, " \n")
    // eslint-disable-next-line no-control-regex -- stripping control characters is the point
    .replace(/[\u0000-\u0009\u000b-\u001f\u007f\ufffe\uffff]|\p{Cs}/gu, "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");

const coordinate = (value: number, positive: string, negative: string): string => {
  const size = Math.abs(value);
  const degrees = Math.trunc(size);
  return `${String(degrees)},${((size - degrees) * 60).toFixed(6)}${value < 0 ? negative : positive}`;
};

/** The details as an XMP file that only fills gaps (design D7); null when there is nothing to say. */
export function xmpFor(details: Details): string | null {
  const { taken, caption, place: at } = details;
  if (taken === null && caption === "" && !at) return null;
  const fields = ["<stube:supplement>True</stube:supplement>"];
  if (taken !== null)
    fields.push(`<exif:DateTimeOriginal>${new Date(taken).toISOString().slice(0, 19)}Z</exif:DateTimeOriginal>`);
  if (at) {
    fields.push(
      `<exif:GPSLatitude>${coordinate(at.latitude, "N", "S")}</exif:GPSLatitude>`,
      `<exif:GPSLongitude>${coordinate(at.longitude, "E", "W")}</exif:GPSLongitude>`,
    );
    if (at.altitude !== 0)
      fields.push(
        `<exif:GPSAltitude>${String(Math.round(Math.abs(at.altitude) * 100))}/100</exif:GPSAltitude>`,
        `<exif:GPSAltitudeRef>${at.altitude < 0 ? "1" : "0"}</exif:GPSAltitudeRef>`,
      );
  }
  if (caption !== "")
    fields.push(
      `<dc:description><rdf:Alt><rdf:li xml:lang="x-default">${escape(caption)}</rdf:li></rdf:Alt></dc:description>`,
    );
  return `<?xpacket begin="\uFEFF" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Stube">
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
<rdf:Description rdf:about=""
  xmlns:dc="http://purl.org/dc/elements/1.1/"
  xmlns:exif="http://ns.adobe.com/exif/1.0/"
  xmlns:stube="https://stube.dev/ns/1.0/">
${fields.join("\n")}
</rdf:Description>
</rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>
`;
}
