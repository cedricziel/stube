import type { AlbumAudience, AlbumDetail } from "./albums.ts";
import { addAlbumEn, type AddAlbumTexts } from "./texts/add-en.ts";

/**
 * Who will see what a person adds, in one sentence or three. `owner` and the accounts are named where
 * the household names them; `me` is left out.
 */
export function audienceNote(
  audience: AlbumAudience,
  { role, owner }: Pick<AlbumDetail, "role" | "owner">,
  names: ReadonlyMap<string, string>,
  me: string | null,
  texts: AddAlbumTexts = addAlbumEn,
): string {
  const words = texts.audience;
  const others = new Set([...(owner ? [owner] : []), ...audience.accounts]);
  if (me !== null) others.delete(me);
  const isOwner = role === "owner";
  if (isOwner && owner) others.delete(owner);
  if (isOwner && !audience.everyone && others.size === 0) return words.nobody;
  const named = [...others].flatMap((id) => names.get(id) ?? []);
  const unnamed = others.size - named.length;
  if (unnamed > 0) named.push(words.unnamed(unnamed, named.length > 0));
  const who = audience.everyone
    ? words.everyone
    : new Intl.ListFormat(words.list).format(named);
  const several = audience.everyone || others.size > 1;
  const sharer = isOwner
    ? undefined
    : ((owner ? names.get(owner) : undefined) ?? null);
  return words.note(who, several, sharer);
}
