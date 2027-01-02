/** The texts of the photos in an open album, fetched with them. */
import { photosTexts } from "./index.ts";

const photos = (count: number): string =>
  `${String(count)} ${count === 1 ? "photo" : "photos"}`;

export const albumPhotosEn = {
  loading: "Loading photos",
  grid: "Photos in this album",
  arrange: "Arrange photos",
  all: "All",
  days: "Days",
  none: "No photos in this album yet",
  loadFailed: "The photos could not be loaded",
  moreFailed: "More photos could not be loaded",
  moreFailedSaid: "Couldn't load more photos",
  restarted: "Showing this album from the start.",
  /** Why an action on the choice is off. */
  onlyOwn: {
    addOrRemove: "You can add or remove only your own photos.",
    remove: "You can remove only your own photos.",
    add: "You can add only your own photos.",
  },
  onlyAdded: "You can only take out photos you added",
  removing: "Those photos are already being removed",
  coverSet: "Album cover set.",
  coverConflict: "The album was changed elsewhere. Choose the cover again.",
  coverGone: "This album isn't available any more",
  coverRefused: "That photo can't be the album cover",
  coverFailed: "The cover couldn't be set. Try again.",
  removed: "Removed from this album. It's still in your library.",
  removedOfOthers:
    "Removed from this album. It's still in the library of the person who added it.",
  notInAlbum: "That photo isn't in this album any more.",
  removeFailed: "The photo couldn't be removed from the album",
  albumGone: "This album isn't available any more",
  /** What removing a selection did, part by part. */
  summary: {
    removed: (count: number): string =>
      `Removed ${photos(count)} from this album.`,
    missing: (count: number): string =>
      `${photos(count)} ${count === 1 ? "was" : "were"} no longer in it.`,
    leftOut: (count: number): string =>
      `${photos(count)} already being removed ${count === 1 ? "was" : "were"} left out.`,
    kept: (count: number, own: boolean): string =>
      !own
        ? "Whoever added a photo still has it."
        : count === 1
          ? "It's still in your library."
          : "They're still in your library.",
    nothing: "No photos were removed from this album.",
  },
};

export type AlbumPhotosTexts = typeof albumPhotosEn;

/** The grid's texts of the window a component is in; call it while the component is set up. */
export const albumPhotosTexts = (): AlbumPhotosTexts =>
  photosTexts().albumPhotos ?? albumPhotosEn;
