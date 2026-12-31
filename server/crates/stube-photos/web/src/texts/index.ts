import { getContext } from "svelte";
import type { AddAlbumTexts } from "./add-en.ts";
import type { AlbumPageTexts } from "./album-en.ts";
import type { AlbumPhotosTexts } from "./album-photos-en.ts";
import type { AlbumsTexts } from "./albums-en.ts";
import { en } from "./en.ts";
import type { ImportTexts } from "./import-en.ts";
import type { LinksTexts } from "./links-en.ts";
import type { MountedTexts } from "./mounted-en.ts";
import type { PhonesTexts } from "./phones-en.ts";
import type { UploadTexts } from "./upload-en.ts";

/** The window's texts. English leaves out what a screen that is fetched later brings itself. */
export type PhotosTexts = typeof en & { albums?: AlbumsTexts; albumPage?: AlbumPageTexts; albumPhotos?: AlbumPhotosTexts;
  addAlbum?: AddAlbumTexts;
  phones?: PhonesTexts;
  imports?: ImportTexts;
  upload?: UploadTexts;
  mounted?: MountedTexts;
  links?: LinksTexts;
};

/** Under which a window hands its texts to the components inside it. */
export const PHOTOS_TEXTS = Symbol("photos-texts");

/**
 * The texts of the window a component is in; English unless the window provides others. No
 * window does so yet: German is switched on once all of Photos is translated.
 */
export const photosTexts = (): PhotosTexts => getContext<PhotosTexts | undefined>(PHOTOS_TEXTS) ?? en;
