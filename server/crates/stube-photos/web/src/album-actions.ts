import type { Point } from "@stube/ui";
import { mayContribute, type AlbumSummary } from "./albums.ts";
import type { PhotosTexts } from "./texts/index.ts";

/** What can be done with an album: its page draws it, and so does its menu. */
export type AlbumAction = keyof PhotosTexts["albumActions"];

/** An action that the album's page does, asked for from the menu of an album that is not open. */
export interface AlbumStep {
  readonly id: string;
  readonly action: Exclude<AlbumAction, "download">;
}

/** Opens the menu of this album at that point. */
export type AskAlbum = (album: AlbumSummary, at: Point) => boolean;

/** What this person may do with the album; giving it up comes last. */
export function albumActions(
  album: { readonly role: string },
  {
    sharing,
    download,
  }: { readonly sharing: boolean; readonly download: boolean },
): AlbumAction[] {
  const owner = album.role === "owner";
  return [
    ...(owner || mayContribute(album) ? (["add"] as const) : []),
    ...(owner ? (["edit"] as const) : []),
    ...(owner && sharing ? (["share"] as const) : []),
    ...(download ? (["download"] as const) : []),
    ...(owner ? [] : (["leave"] as const)),
  ];
}
