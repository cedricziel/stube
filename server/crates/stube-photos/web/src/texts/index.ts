import { catalogue } from "@stube/ui";
import { getContext } from "svelte";
import type { AddAlbumTexts } from "./add-en.ts";
import type { AlbumPageTexts } from "./album-en.ts";
import type { AlbumPhotosTexts } from "./album-photos-en.ts";
import type { AlbumsTexts } from "./albums-en.ts";
import { en } from "./en.ts";
import type { ImportTexts } from "./import-en.ts";
import type { LinksTexts } from "./links-en.ts";
import type { MapTexts } from "./map-en.ts";
import type { PeopleTexts } from "./people-en.ts";
import type { MountedTexts } from "./mounted-en.ts";
import type { PhonesTexts } from "./phones-en.ts";
import type { UploadTexts } from "./upload-en.ts";

/** The window's texts. English leaves out what a screen that is fetched later brings itself. */
export type PhotosTexts = typeof en & {
  albums?: AlbumsTexts;
  albumPage?: AlbumPageTexts;
  albumPhotos?: AlbumPhotosTexts;
  addAlbum?: AddAlbumTexts;
  phones?: PhonesTexts;
  imports?: ImportTexts;
  upload?: UploadTexts;
  mounted?: MountedTexts;
  links?: LinksTexts;
  people?: PeopleTexts;
  map?: MapTexts;
  /** The titles of failures that the server does not explain, by their English. */
  failures?: Readonly<Record<string, string>>;
};

/** Under which a window hands its texts to the components inside it. */
export const PHOTOS_TEXTS = Symbol("photos-texts");

/** `loadTexts` runs before a window is shown; `pageTexts` is for code outside a component. */
export const { texts: pageTexts, load: loadTexts } = catalogue<PhotosTexts>(
  en,
  () => import("./de.ts").then((m) => m.de),
  () => import("./de-formal.ts").then((m) => m.deFormal),
);

/** Whether the page speaks another language than the one the code is written in. A few narrow layouts also
    go by it: translated words are longer, so they give way to icons sooner. */
export const translated = (): boolean => pageTexts().failures !== undefined;

/** A failure title written in English beside the request it belongs to, as the page says it. */
export const said = (title: string): string =>
  pageTexts().failures?.[title] ?? title;

/** The texts of the window a component is in; English unless the window provides others. */
export const photosTexts = (): PhotosTexts =>
  getContext<PhotosTexts | undefined>(PHOTOS_TEXTS) ?? en;
