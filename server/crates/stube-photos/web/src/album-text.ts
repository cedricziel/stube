/**
 * What the album screens put into words from an album. Only screens that are fetched later import
 * this, so their texts stay out of the window's entry.
 */
import {
  MAX_DESCRIPTION,
  MAX_TITLE,
  type AlbumDraft,
  type AlbumSummary,
  type Validated,
  type DraftErrors,
} from "./albums.ts";
import { albumsEn, type AlbumsTexts } from "./texts/albums-en.ts";

/** The line under one of the member's own albums. */
export const ownCaption = (
  album: AlbumSummary,
  texts: AlbumsTexts = albumsEn,
): string =>
  album.shared
    ? texts.shared(texts.items(album.count))
    : texts.items(album.count);

/** The line under a shared album's title, or its count alone while the owner's name is not known. */
export const sharedCaption = (
  album: AlbumSummary,
  names: ReadonlyMap<string, string>,
  texts: AlbumsTexts = albumsEn,
): string => {
  const name = album.owner ? names.get(album.owner) : undefined;
  return name
    ? texts.sharedBy(name, texts.items(album.count))
    : texts.items(album.count);
};

/** The length in characters (code points), as the server counts it. */
const characters = (text: string): number => Array.from(text).length;

/** The draft as it would be sent, or what is wrong with it. */
export function validateDraft(
  draft: AlbumDraft,
  texts: AlbumsTexts = albumsEn,
): Validated {
  const title = draft.title.trim();
  const errors: DraftErrors = {};
  if (title === "") errors.title = texts.draft.titleMissing;
  else if (characters(title) > MAX_TITLE)
    errors.title = texts.draft.titleLong(MAX_TITLE);
  if (characters(draft.description) > MAX_DESCRIPTION)
    errors.description = texts.draft.descriptionLong(MAX_DESCRIPTION);
  if (errors.title !== undefined || errors.description !== undefined)
    return { ok: false, errors };
  return { ok: true, value: { title, description: draft.description } };
}
