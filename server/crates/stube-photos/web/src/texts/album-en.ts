/** The texts of one album's page and of its dialogs, fetched with them. */
import { photosTexts } from "./index.ts";

const number = (count: number): string =>
  new Intl.NumberFormat("en").format(count);

export const albumPageEn = {
  /** The page's region, and its heading when the album could not be read. */
  title: "Album",
  back: "Back to Albums",
  moreActions: "More album actions",
  loading: "Loading album",
  loadFailed: "The album could not be loaded",
  unavailable: "This album isn't available",
  saved: "Album saved",
  reordered: "This album's order changed. Showing it from the start.",
  added: (count: number): string =>
    count === 1 ? "Added 1 photo." : `Added ${String(count)} photos.`,
  left: (title: string | undefined): string =>
    `You left “${title ?? "the album"}”`,
  /** Who added a photo, where that is the person themselves or somebody who is gone. */
  you: "you",
  someone: "someone who left",
  sharedBy: (name: string): string => `Shared by ${name}`,
  empty: {
    owner: "Photos added to it show up here.",
    contributor: "Photos you and others add show up here.",
    viewer: "Photos its owner shares will appear here.",
  },
  everyone: "Everyone",
  withEveryone: "Shared with everyone in the household",
  withPeople: (people: readonly string[]): string =>
    `Shared with ${new Intl.ListFormat("en").format(people)}`,
  contents: {
    photos: (count: number): string => (count === 1 ? "photo" : "photos"),
    videos: (count: number): string => (count === 1 ? "video" : "videos"),
  },
  edit: {
    title: "Edit album",
    name: "Title",
    description: "Description",
    sort: "Sort photos",
    sorts: {
      taken_desc: "Newest taken first",
      taken_asc: "Oldest taken first",
      added_desc: "Recently added first",
    },
    elsewhere: (value: string): string => `Changed elsewhere to “${value}”`,
    sortElsewhere: (value: string): string =>
      `Sort was changed elsewhere to “${value}”`,
    cancel: "Cancel",
    save: "Save",
    savedPartly: "Saved. Your newer changes aren't saved yet.",
    stale: "This album changed. Review and save again.",
    notReloaded: "This album changed and couldn't be reloaded. Try again.",
    gone: "That album isn't available any more",
    failed: "The album couldn't be saved. Try again.",
  },
  leave: {
    title: "Leave album",
    checking: "Loading",
    cancel: "Cancel",
    confirm: "Leave",
    failed: "Could not leave the album. Try again.",
    /**
     * What the dialog asks, by the photos others then lose and whether the album is left behind, so
     * that nobody can share it with the member again.
     */
    question: (
      title: string,
      lost: number | "some",
      behind: boolean,
    ): string => {
      const asked = `Leave “${title}”? You will no longer see it.`;
      const never =
        " Nobody can share it with you again, so this cannot be undone.";
      if (lost !== "some" && lost < 1) return behind ? asked + never : asked;
      const photos =
        lost === "some"
          ? "any photos"
          : lost === 1
            ? "the photo"
            : `the ${number(lost)} photos`;
      const gone = `${asked} Others will no longer see ${photos} you added`;
      return behind
        ? `${gone}.${never}`
        : `${gone}, until the album is shared with you again.`;
    },
  },
  share: {
    title: (title: string): string => `Share “${title}”`,
    looking: "Can view",
    adding: "Can view and add",
    intro: (adding: boolean): string =>
      adding
        ? "People you share with can look at the photos and videos. With “Can view and add” they can also add their own and take those out again."
        : "People you share with can look at the photos and videos. They cannot add, change or remove any.",
    backup:
      "If a phone’s backup fills this album, new photos are added and shared too, with their location.",
    done: "Done",
    stopThroughEveryone: (who: string, losesAdding: boolean): string =>
      `Stop sharing with ${who}? They can still see the album through “Everyone in the household”.${losesAdding ? " They can no longer add to it." : ""}`,
    stopEveryone:
      "Stop sharing with everyone in the household? People you chose by name keep the album. The others lose it, and what they added is no longer shown.",
    stop: (who: string): string =>
      `Stop sharing with ${who}? They lose the album, and the others no longer see what they added.`,
    /** How many photos others do not see; the words of the Photos app. */
    notShown: (count: number): string => {
      if (count < 1) return "Others see every photo in this album.";
      const why = "They only see photos you can edit and have not hidden.";
      return count === 1
        ? `1 photo is not shown to others. ${why}`
        : `${number(count)} photos are not shown to others. ${why}`;
    },
  },
};

export type AlbumPageTexts = typeof albumPageEn;

/** The page's texts of the window a component is in; call it while the component is set up. */
export const albumPageTexts = (): AlbumPageTexts =>
  photosTexts().albumPage ?? albumPageEn;
