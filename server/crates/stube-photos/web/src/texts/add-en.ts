/**
 * The texts of adding photos to an album and of an assistant's suggestion, fetched with the screens
 * that say them. What an add did is in the window's own texts, which the window says itself.
 */
import { photosTexts } from "./index.ts";

export const addAlbumEn = {
  title: "Add to album",
  albums: "Albums",
  choose: "Choose an album",
  none: "You have no albums yet. Create one to add these photos to it.",
  moreFailed: "More albums could not be loaded.",
  sharedFailed: "Shared albums could not be loaded.",
  cancel: "Cancel",
  add: "Add",
  retry: "Retry",
  audience: {
    loading: "Loading who can see this album",
    failed: "Who can see this album could not be loaded.",
    tryAgain: "Try again",
    refused: "You can no longer add photos to this album.",
    nobody: "Nobody else can see this album now.",
    everyone: "Everyone in the household",
    /** The people whose names are not known, after the named ones. */
    unnamed: (count: number, others: boolean): string =>
      `${String(count)} ${others ? "other " : ""}${count === 1 ? "person" : "people"}`,
    list: "en",
    /** `several` names more than one person; `sharer` is named to someone who does not own the album. */
    note: (
      who: string,
      _several: boolean,
      sharer: string | null | undefined,
    ): string => {
      const later =
        sharer === undefined
          ? ""
          : `${sharer ?? "The owner"} can share the album with more people later. `;
      return `${who} can see what you add. ${later}Originals include where a photo was taken.`;
    },
  },
  photos: {
    title: (album: string): string => `Add photos to “${album}”`,
    fromComputer: "Choose from your computer",
    upload: (count: number): string => `Upload and add ${String(count)}`,
    clear: "Clear",
    files: "Files to upload",
    loading: "Loading your photos",
    loadFailed: "Your photos could not be loaded",
    none: "No photos in your library yet",
    noneMeaning: "Photos you upload can be added to this album.",
    grid: "Your photos",
    moreFailed: "More photos could not be loaded.",
    selected: (count: number): string => `${String(count)} selected`,
  },
  review: {
    open: "Album from assistant",
    menu: "More album actions",
    title: "Album suggested by your assistant",
    unavailable:
      "No suggested album. An assistant can suggest one for two minutes; it may have expired, or you may no longer have access.",
    album: "Album",
    albumId: "Album ID",
    server: "Server",
    account: "Account",
    household: "Household",
    compare:
      "Compare the album ID with your assistant’s suggestion. Opening the album won’t download anything.",
    checking: "Checking for a suggestion…",
    close: "Close",
    cancel: "Cancel",
    confirm: "Open album",
  },
};

export type AddAlbumTexts = typeof addAlbumEn;

/** These texts for the window a component is in; call it while the component is set up. */
export const addAlbumTexts = (): AddAlbumTexts =>
  photosTexts().addAlbum ?? addAlbumEn;
