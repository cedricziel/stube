/**
 * The texts of the list of albums in English. They stand apart from the window's own, so that they
 * are fetched with the screens that say them.
 */
import { photosTexts } from "./index.ts";

const items = (count: number): string =>
  `${new Intl.NumberFormat("en").format(count)} ${count === 1 ? "item" : "items"}`;

export const albumsEn = {
  /** The name of the screen: its region and its heading. */
  title: "Albums",
  switch: "Albums to show",
  mine: "My albums",
  sharedWithMe: "Shared with me",
  links: "Shared links",
  newAlbum: "New album",
  loading: "Loading albums",
  loadFailed: "The albums could not be loaded",
  none: "No albums yet",
  noneMeaning: "Albums you create show up here.",
  nothingShared: "Nothing shared with you yet",
  nothingSharedMeaning:
    "Albums people in your household share with you will appear here.",
  countUnavailable: "Count unavailable",
  countUpdating: "Updating count…",
  more: "Show more albums",
  allShown: "All albums shown",
  moreFailed: "Couldn't load more albums",
  created: "Album created",
  items,
  shared: (held: string): string => `${held} · Shared`,
  sharedBy: (name: string, held: string): string =>
    `Shared by ${name} · ${held}`,
  leftBehind: {
    entry: (count: number): string => `Albums left behind (${String(count)})`,
    title: "Albums left behind",
    back: "Back to Albums",
    none: "No albums left behind",
    meaning:
      "The people who shared these albums have left the household, so only a household owner can delete them.",
    someone: "Someone who left",
    seenBy: (people: number, everyone: boolean): string =>
      everyone
        ? "Everyone in the household sees it"
        : people === 1
          ? "1 person sees it"
          : `${String(people)} people see it`,
    delete: "Delete",
    deleteOf: (title: string): string => `Delete: ${title}`,
    dialog: "Delete album",
    question: (title: string): string =>
      `Delete “${title}”? The album is deleted for everyone who can see it. No photo is deleted: the photos stay with their owners.`,
    cancel: "Cancel",
    confirm: "Delete album",
    deleted: (title: string): string => `“${title}” is deleted.`,
    failed: "Could not delete the album. Try again.",
    deleteFailed: "The album could not be deleted",
  },
  create: {
    title: "New album",
    name: "Title",
    description: "Description",
    cancel: "Cancel",
    submit: "Create album",
    pending: "Still creating this album. Try again in a moment.",
    notAllowed: "You can't create albums",
    failed: "The album could not be created. Try again.",
    offline:
      "The album could not be created. Check your connection and try again.",
    gone: "The album couldn't be created",
    createFailed: "The album could not be created",
  },
  draft: {
    titleMissing: "Enter a title",
    titleLong: (max: number): string =>
      `A title is at most ${String(max)} characters`,
    descriptionLong: (max: number): string =>
      `A description is at most ${String(max)} characters`,
  },
};

export type AlbumsTexts = typeof albumsEn;

/** The list's texts of the window a component is in; call it while the component is set up. */
export const albumsTexts = (): AlbumsTexts => photosTexts().albums ?? albumsEn;
