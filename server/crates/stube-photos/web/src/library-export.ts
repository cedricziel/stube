/**
 * What an exported library holds: its pictures with the details from their JSON files, its albums,
 * and one line for everything else (change `photos-library-import`, design D3 to D5).
 */
import { MAX_TITLE } from "./albums.ts";
import type { Selection, Source } from "./library-source.ts";
import { accepted } from "./upload-destination.ts";
import { NOTES } from "./library-notes.ts";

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
  /** Only a cut-off name connects the details with it, so they may be another picture's. */
  readonly unsure: boolean;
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
  /** The person should look at it. */
  readonly listed: boolean;
}

export interface LibraryExport {
  readonly items: readonly ExportItem[];
  readonly albums: readonly ExportAlbum[];
  readonly lines: readonly Line[];
}

const MAX_JSON = 1024 * 1024;
/** Exports cut names at 46 characters or a little more. */
const CUT = 40;
/** A picture's name shorter than this, with its extension, was not cut. */
const PICTURE_CUT = 46;
const SUPPLEMENT = "supplemental-metadata";
const EDITED =
  "edited bearbeitet modifié modifiée editado editada modificato modificata bewerkt edytowane redigerad redigeret redigert muokattu upraveno 編集済み 已修改 수정됨".split(
    " ",
  );
const VIDEO =
  /\.(?:mp4|mov|mkv|webm|3gp|avi|m4v|mp|mpg|mpeg|wmv|mts|m2ts|flv|vob|asf|3g2|divx)$/i;
const OTHER_PHOTO =
  /\.(?:bmp|jp2|jxl|psd|svg|ico|srw|pef|x3f|nrw|raw|jfif|jpe)$/i;
/** MP4 under another name. */
const MP4 = /\.(?:m4v|mp)$/i;
/** What a Mac adds to a ZIP for its own use: these look like pictures and details, but are neither. */
const MAC = /(?:^|\/)(?:__MACOSX\/|\._[^/]*$)/;
const NO_DETAILS = NOTES.noDetails;
const BROKEN = NOTES.broken;
/** The line of a JSON file that nobody could read, whether or not a picture needs it. */
export const UNREAD = NOTES.unread;
export const UNSURE = NOTES.unsure;
export const NO_PICTURE = NOTES.noPicture;
const IN_TRASH = NOTES.inTrash;
/** What exports hold besides pictures. */
const PLAIN =
  /(?:\.(?:html?|css|js|txt|csv)|(?:^|\/)(?:\.DS_Store|Thumbs\.db|desktop\.ini))$/i;

const YEAR_ALBUM =
  /^(?:(?:photos from|photos de|photos du|fotos von|fotos aus|fotos de|fotos del|foto del|foto dal|foto['’]s uit|zdjęcia z|foton från|bilder från|bilder fra|billeder fra|kuvat vuodelta|fotky z) (?:19|20)\d\d|(?:19|20)\d\d\s?年の写真)$/i;
const YEAR = /^(?:19|20)\d\d(?!\d)|(?<!\d)(?:19|20)\d\d$/;
const ARCHIVE = new Set(
  "archive archives archiv archivo archivio archief arquivo arkiv アーカイブ".split(
    " ",
  ),
);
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
  typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
const text = (value: unknown): string =>
  typeof value === "string" ? value.normalize() : "";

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
        altitude:
          typeof altitude === "number" && Number.isFinite(altitude)
            ? altitude
            : 0,
      };
  }
  return null;
}

function time(value: unknown): number | null {
  const { timestamp } = record(value);
  if (typeof timestamp !== "string" || !/^-?\d{1,12}$/.test(timestamp))
    return null;
  const taken = Number(timestamp) * 1000;
  // Before the first photograph, or a hundred years ahead, is no date.
  return taken > Date.UTC(1820, 0) && taken < Date.UTC(2130, 0) ? taken : null;
}

interface Json {
  /** Several when more than one part holds this path. */
  readonly sources: readonly Source[];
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
    sources: [source],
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
  if (!("photoTakenTime" in value))
    return { ...base, title, kind: "title" in value ? "folder" : "none" };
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
  if (dot > 0 && SUPPLEMENT.startsWith(plain.slice(dot + 1)))
    plain = plain.slice(0, dot);
  return { whole, plain, counter: counted?.[2] ?? "" };
}

interface Media {
  /** Several when more than one part holds this path: one picture, told once. */
  readonly sources: Source[];
  readonly name: string;
  readonly folder: string;
  readonly kind: ExportItem["kind"];
  readonly video: boolean;
  readonly parts: Name;
  json: Json | null;
  /** The picture that lent its details. */
  lender: string | null;
  /** The details, or their absence, rest on a name that the export cut. */
  unsure: boolean;
}

const key = (name: string, counter: string): string => `${counter}/${name}`;

const bytes = new TextEncoder();
/**
 * Whether a name may have been cut at `limit`. An export may count bytes, or characters before the
 * accents were joined; this is the largest of those.
 */
const reaches = (name: string, limit: number): boolean =>
  bytes.encode(name.normalize("NFD")).length >= limit;
/** Where to look for the names that begin like this one. */
const beginning = (name: string): string =>
  name.slice(0, name.length >= CUT ? CUT : 4);

const ending = (name: string): string => {
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot).toLowerCase().replace(".jpeg", ".jpg") : "";
};
const isMedia = (name: string): boolean =>
  accepted({ name, type: "" }) ||
  MP4.test(name) ||
  VIDEO.test(name) ||
  OTHER_PHOTO.test(name);

/**
 * Whether `title`, the full name of the picture before the export, can be `m`: the same name, or
 * one that the export cut. It writes `_` for characters a file name may not have.
 */
function agrees(title: string, m: Media): "same" | "cut" | null {
  const typed = isMedia(title);
  if (typed && ending(title) !== ending(m.name)) return null;
  const whole = Array.from(
    typed ? title.slice(0, title.lastIndexOf(".")) : title,
  );
  for (const stem of [m.parts.stem, m.name.slice(0, m.name.lastIndexOf("."))]) {
    const held = Array.from(stem);
    if (held.length > whole.length) continue;
    if (
      !held.every(
        (c, at) =>
          c === whole[at] ||
          (c === "_" && !/[A-Za-z0-9]/.test(whole[at] ?? "")),
      )
    )
      continue;
    if (held.length === whole.length) return "same";
    if (reaches(m.name, PICTURE_CUT)) return "cut";
  }
  return null;
}

/** The details all of `others` share; null when they differ or one has none, so nothing is certain. */
function shared(others: readonly Media[]): Json | null {
  const [first, ...rest] = others.map((o) => o.json);
  const told = (json: Json | null | undefined): string =>
    JSON.stringify(
      json && [json.kind, json.details, json.trashed, json.archived],
    );
  return first &&
    rest.every((json) => json === first || told(json) === told(first))
    ? first
    : null;
}

/** The same JSON file from several parts as one. The trash mark of any counts. */
function merged(jsons: readonly Json[]): Json[] {
  const byName = new Map<string, Json>();
  for (const json of jsons) {
    const held = byName.get(json.name);
    if (!held) {
      byName.set(json.name, json);
      continue;
    }
    const base = held.kind === "broken" ? json : held;
    byName.set(json.name, {
      ...base,
      sources: [...held.sources, ...json.sources],
      trashed: held.trashed || json.trashed,
      archived: held.archived || json.archived,
    });
  }
  return [...byName.values()];
}

/** Gives every picture of one folder its JSON file, where that is certain. */
function match(media: readonly Media[], jsons: readonly Json[]): void {
  const full = new Map(media.map((m) => [m.name, m]));
  const plain = new Map(
    media.map((m) => [key(m.parts.plain, m.parts.counter), m]),
  );
  const cut = new Map<string, Media[]>();
  const stems = new Map<string, Media[]>();
  const push = (map: Map<string, Media[]>, at: string, m: Media): void => {
    const list = map.get(at);
    if (list) list.push(m);
    else map.set(at, [m]);
  };
  for (const m of media) {
    push(stems, key(m.parts.stem, m.parts.counter), m);
    if (reaches(m.parts.stem, CUT))
      for (const start of new Set([
        beginning(m.parts.stem),
        m.parts.stem.slice(0, 4),
      ]))
        push(cut, key(start, m.parts.counter), m);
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
  // The names only say that they may belong together. The title inside decides, whole ones first.
  const taken = new Set<Json>();
  const long = later
    .map((json) => ({ json, named: jsonName(json.name) }))
    .filter((l) => reaches(l.named.plain, CUT));
  type Long = (typeof long)[number];
  const fit = ({ json, named }: Long, m: Media): "same" | "cut" | null =>
    // A name that goes on where a short one ends says that the short one was not cut.
    m.parts.plain.startsWith(named.plain) ||
    (m.parts.stem.length >= CUT && named.plain.startsWith(m.parts.stem))
      ? json.title === ""
        ? "cut"
        : agrees(json.title, m)
      : null;
  const fitting = (one: Long, how: "same" | "cut"): Media[] =>
    (cut.get(key(beginning(one.named.plain), one.named.counter)) ?? []).filter(
      (m) => !m.json && fit(one, m) === how,
    );
  for (const one of long) {
    const [only, ...more] = fitting(one, "same");
    if (!only || more.length > 0) continue;
    only.json = one.json;
    taken.add(one.json);
  }
  // A counter does not tell two cut names apart for certain: each side may fit only one of the other.
  const open = media.filter((m) => !m.json);
  const left = long.filter((one) => !taken.has(one.json));
  for (const one of left)
    for (const m of fitting(one, "cut")) {
      m.unsure = true;
      const alone =
        !open.some((other) => other !== m && fit(one, other)) &&
        !left.some((other) => other !== one && fit(other, m));
      if (alone) m.json = one.json;
    }
  for (const m of media) {
    if (m.json) continue;
    const { stem, counter } = m.parts;
    const dash = stem.lastIndexOf("-");
    const tail = stem.slice(dash + 1);
    const edited =
      dash > 0 &&
      EDITED.some(
        (word) =>
          word === tail ||
          (stem.length > CUT && tail !== "" && word.startsWith(tail)),
      );
    let originals = edited
      ? (stems.get(key(stem.slice(0, dash), counter)) ?? [])
      : [];
    for (const like of [
      (o: Media) => o.video === m.video,
      (o: Media) => ending(o.name) === ending(m.name),
    ])
      if (originals.some(like)) originals = originals.filter(like);
    // The video of a Live Photo: `IMG_1.MP4` with `IMG_1.HEIC`, `X.MP` with `X.MP.jpg`.
    const stills = m.video
      ? [
          ...(stems.get(key(stem, counter)) ?? []),
          ...(stems.get(key(m.name, "")) ?? []),
        ].filter((o) => !o.video)
      : [];
    for (const lenders of [originals, stills])
      if (!m.json && (m.json = shared(lenders))) {
        m.lender = lenders[0]?.name ?? null;
        m.unsure = lenders.some((lender) => lender.unsure);
      }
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
    listed: true,
  }));
  const media: Media[] = [];
  const details: Source[] = [];
  const known = new Map<string, Media>();
  for (const source of selection.sources) {
    const [folder, name] = split(source.path);
    if (MAC.test(source.path)) {
      lines.push({
        path: source.path,
        outcome: "other",
        note: NOTES.macFile,
        listed: false,
      });
      continue;
    }
    const shows = accepted({ name, type: "" }) || MP4.test(name);
    const video = VIDEO.test(name);
    if (/\.json$/i.test(name)) details.push(source);
    else if (isMedia(name)) {
      // One path of one size is one picture, whichever parts hold it.
      const at = `${String(source.size)}/${source.path}`;
      const held = known.get(at);
      if (held) {
        held.sources.push(source);
        continue;
      }
      const m: Media = {
        sources: [source],
        name,
        folder,
        kind: !shows ? "other" : video ? "video" : "photo",
        video,
        parts: nameOf(name),
        json: null,
        lender: null,
        unsure: false,
      };
      known.set(at, m);
      media.push(m);
    } else {
      const plain = PLAIN.test(source.path);
      lines.push({
        path: source.path,
        outcome: "other",
        note: plain ? NOTES.notMedia : NOTES.unknownType,
        listed: !plain,
      });
    }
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
  const pathOf = (one: Json | Media): string => one.sources[0]?.path ?? "";
  const partOf = (json: Json): number => json.sources[0]?.part ?? 0;
  jsons.sort((a, b) => byPath(pathOf(a), pathOf(b)) || partOf(a) - partOf(b));
  media.sort((a, b) => byPath(pathOf(a), pathOf(b)));

  const mediaIn = byFolder(media);
  const jsonsIn = byFolder(jsons);
  for (const [folder, held] of mediaIn) {
    const all = (jsonsIn.get(folder) ?? []).filter(
      (json) => json.kind === "picture" || json.kind === "broken",
    );
    const times = new Map<string, number>();
    for (const m of held) times.set(m.name, (times.get(m.name) ?? 0) + 1);
    match(
      held.filter((m) => times.get(m.name) === 1),
      merged(all),
    );
    // Different pictures at one path: only the details in the same part are certainly theirs.
    for (const m of held)
      if (times.get(m.name) !== 1) {
        const parts = new Set(m.sources.map((source) => source.part));
        match([m], merged(all.filter((json) => parts.has(partOf(json)))));
      }
  }

  const inTrash = (folder: string): boolean => {
    const named =
      jsonsIn.get(folder)?.some((json) => json.kind === "folder") ?? false;
    return !named && TRASH.has(split(folder)[1].toLowerCase());
  };
  const items: ExportItem[] = [];
  for (const m of media) {
    if (m.json?.trashed || inTrash(m.folder)) {
      // Only another picture is marked as trashed, so the person should know.
      const lender = inTrash(m.folder) ? null : m.lender;
      const unsure = !inTrash(m.folder) && m.unsure;
      const note =
        lender !== null
          ? `Left out because ${lender} is in the trash of the export`
          : unsure
            ? NOTES.trashedName
            : IN_TRASH;
      for (const { path } of m.sources)
        lines.push({
          path,
          outcome: "trash",
          note,
          listed: lender !== null || unsure,
        });
      continue;
    }
    const note =
      m.kind === "other"
        ? NOTES.onlyFiles
        : !m.json
          ? m.unsure
            ? UNSURE
            : NO_DETAILS
          : m.json.kind === "broken"
            ? BROKEN
            : m.json.details?.taken === null
              ? NOTES.noDate
              : m.video && (m.json.details?.caption || m.json.details?.place)
                ? NOTES.videoPlace
                : null;
    for (const source of m.sources)
      items.push({
        source,
        name: m.name,
        folder: m.folder,
        kind: m.kind,
        mediaType: MP4.test(m.name) ? "video/mp4" : null,
        details: m.json?.details ?? null,
        archived: m.json?.archived ?? false,
        unsure: m.unsure,
        note,
      });
  }

  const used = new Set(media.flatMap((m) => m.json?.sources ?? []));
  for (const json of jsons) {
    const path = pathOf(json);
    if (json.kind === "none")
      lines.push({
        path,
        outcome: "other",
        note: NOTES.describesNothing,
        listed: false,
      });
    else {
      const placed =
        json.kind === "folder" ||
        json.sources.some((source) => used.has(source));
      const note = json.kind === "broken" ? UNREAD : placed ? null : NO_PICTURE;
      lines.push({ path, outcome: "details", note, listed: note !== null });
    }
  }

  const titles = new Set<string>();
  const folders = [...new Set(items.map((item) => item.folder))].sort(byPath);
  const albums = folders.flatMap((folder) => {
    const title = albumTitle(folder, jsonsIn.get(folder) ?? [], folders);
    return title === null ? [] : [{ folder, title }];
  });
  // Titles that say which folder they are come first; only a second one of those is numbered here.
  const first = new Set<ExportAlbum>();
  for (const album of albums)
    if (!titles.has(album.title)) {
      titles.add(album.title);
      first.add(album);
    }
  return {
    items,
    albums: albums.map((album) => {
      if (first.has(album)) return album;
      let title = album.title;
      for (let n = 2; titles.has(title); n += 1)
        title = `${album.title} (${String(n)})`;
      titles.add(title);
      return { ...album, title };
    }),
    lines,
  };
}

/** The title of the album `folder` stands for; null when it is none. */
function albumTitle(
  folder: string,
  jsons: readonly Json[],
  folders: readonly string[],
): string | null {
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
  if (own) {
    // Exports number the folders of albums with one title. The number does not depend on which parts
    // were chosen, so an album keeps its title when they are imported one at a time.
    const number = /\((\d+)\)$/.exec(name);
    return number && !title.endsWith(number[0])
      ? `${title} (${String(Number(number[1]) + 1)})`
      : title;
  }
  const lower = name.toLowerCase();
  const container = folders.some((other) => other.startsWith(`${folder}/`));
  return container || YEAR.test(name) || ARCHIVE.has(lower) || TRASH.has(lower)
    ? null
    : title;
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

const coordinate = (
  value: number,
  positive: string,
  negative: string,
): string => {
  const size = Math.abs(value);
  const degrees = Math.trunc(size);
  return `${String(degrees)},${((size - degrees) * 60).toFixed(6)}${value < 0 ? negative : positive}`;
};

/** Whether there is anything to say. */
export const speaks = (details: Details | null): details is Details =>
  details !== null &&
  (details.taken !== null || details.caption !== "" || details.place !== null);

/** The details as an XMP file that only fills gaps (design D7); null when there is nothing to say. */
export function xmpFor(details: Details): string | null {
  const { taken, caption, place: at } = details;
  if (!speaks(details)) return null;
  const fields = ["<stube:supplement>True</stube:supplement>"];
  if (taken !== null)
    fields.push(
      `<exif:DateTimeOriginal>${new Date(taken).toISOString().slice(0, 19)}Z</exif:DateTimeOriginal>`,
    );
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
