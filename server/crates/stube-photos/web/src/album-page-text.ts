/**
 * What an album's page puts into words from an album. Only the page and its dialogs import this, so
 * their texts stay out of the window's entry.
 */
import { newLabel, type AlbumTotals } from "./albums.ts";
import type { TimelineAsset } from "./timeline.ts";
import { albumPageEn, type AlbumPageTexts } from "./texts/album-en.ts";
import { en } from "./texts/en.ts";
import type { PhotosTexts } from "./texts/index.ts";

/** The orders an album's photos can be in, by the names the server knows them under. */
const SORTS = ["taken_desc", "taken_asc", "added_desc"] as const;

const known = (sort: string): sort is (typeof SORTS)[number] =>
  (SORTS as readonly string[]).includes(sort);

/** What a sort is called to a member; a sort this client does not know is shown as the server names it. */
export const sortLabel = (
  sort: string,
  texts: AlbumPageTexts = albumPageEn,
): string => (known(sort) ? texts.edit.sorts[sort] : sort);

/** The sorts to choose from; `current` is offered too where this client does not know it. */
export const sortOptions = (
  current: string,
  texts: AlbumPageTexts = albumPageEn,
) =>
  [...SORTS, ...(known(current) ? [] : [current])].map((value) => ({
    value,
    label: sortLabel(value, texts),
  }));

/** The roles an album is shared as; each gives more than the one before it. */
export const shareRoles = (
  adding: boolean,
  texts: AlbumPageTexts = albumPageEn,
): Readonly<Record<string, string>> => ({
  viewer: texts.share.looking,
  ...(adding && { contributor: texts.share.adding }),
});

/**
 * What the share screen says of the photos others do not see. Nothing while the server sends no
 * count: that is so before the first share, and the album read cannot tell it from a library too
 * large to count.
 */
export const notShownLabel = (
  count: number | null | undefined,
  texts: AlbumPageTexts = albumPageEn,
): string | null =>
  count === null || count === undefined ? null : texts.share.notShown(count);

/** Keeps a number with its word and a date together: a line breaks after "·" or ",". */
const NBSP = "\u00a0";

/** "July 12 – 14, 2026 · 2 photos, 1 video"; nothing for an empty album or one not known. */
export function totalsLine(
  totals: AlbumTotals | null,
  locale: string,
  texts: AlbumPageTexts = albumPageEn,
): string {
  if (!totals) return "";
  const { photos, videos } = totals;
  const [first, last] = [totals.first_taken, totals.last_taken].map((taken) =>
    Date.parse(`${taken?.slice(0, 10) ?? ""}T00:00:00Z`),
  );
  const dates =
    first === undefined ||
    last === undefined ||
    !Number.isFinite(first) ||
    !Number.isFinite(last)
      ? ""
      : new Intl.DateTimeFormat(locale, {
          dateStyle: "long",
          timeZone: "UTC",
        })
          .formatRange(first, last)
          .replace(/\u2009/g, "\u202f")
          .replace(/ /g, NBSP)
          // A line breaks after the dash only between two full dates, which are long in any language.
          .replace(
            /(\p{L}.*–)(\s?)(.*\p{L})|–/u,
            (dash: string, before?: string, _space?: string, after?: string) =>
              before && after ? `${before} ${after}` : `${dash}\u2060`,
          );
  const counted = (count: number, word: (count: number) => string): string =>
    `${count.toLocaleString(locale)}${NBSP}${word(count)}`;
  const counts = [
    ...(photos > 0 ? [counted(photos, texts.contents.photos)] : []),
    ...(videos > 0 ? [counted(videos, texts.contents.videos)] : []),
  ].join(", ");
  return dates && counts ? `${dates}${NBSP}· ${counts}` : counts;
}

/** `contents` followed by what of the album is new to the member. */
export function withNews(
  contents: string,
  totals: AlbumTotals | null,
  texts: PhotosTexts = en,
): string {
  const news =
    totals &&
    newLabel(
      { never_opened: totals.never_opened, new_count: totals.new },
      texts,
    );
  return [contents, news?.replace(" ", NBSP)].filter(Boolean).join(`${NBSP}· `);
}

/** [`totalsLine`] of a whole album's items. */
export function contentsLine(
  items: readonly Pick<TimelineAsset, "kind" | "taken_local">[],
  locale: string,
  texts: AlbumPageTexts = albumPageEn,
): string {
  // The day leads `taken_local` at a fixed width, so the text orders by day.
  const days = items
    .map((item) => item.taken_local.slice(0, 10))
    .filter((day) => !Number.isNaN(Date.parse(day)));
  const videos = items.filter((item) => item.kind === "video").length;
  const totals: AlbumTotals = {
    photos: items.length - videos,
    videos,
    new: 0,
    never_opened: false,
    ...(days.length > 0 && {
      first_taken: days.reduce((first, day) => (day < first ? day : first)),
      last_taken: days.reduce((last, day) => (day > last ? day : last)),
    }),
  };
  return totalsLine(totals, locale, texts);
}
