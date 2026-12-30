import { getContext } from "svelte";
import { en } from "./en.ts";

export type PhotosTexts = typeof en;

/** Under which a window hands its texts to the components inside it. */
export const PHOTOS_TEXTS = Symbol("photos-texts");

/**
 * The texts of the window a component is in; English unless the window provides others. No
 * window does so yet: German is switched on once all of Photos is translated.
 */
export const photosTexts = (): PhotosTexts => getContext<PhotosTexts | undefined>(PHOTOS_TEXTS) ?? en;
