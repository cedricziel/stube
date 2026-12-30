/** The texts of the Photos window in English, the language the other catalogues follow. */
type Kind = "all" | "photo" | "video";

const plural = (kind: Kind): string => (kind === "video" ? "videos" : "photos");
const singular = (kind: Kind): string => (kind === "video" ? "video" : "photo");
const capital = (word: string): string => word.charAt(0).toUpperCase() + word.slice(1);

const photos = (count: number): string => (count === 1 ? "photo" : "photos");
const verb = (flag: "favourite" | "archived", value: boolean): string =>
  flag === "favourite" ? (value ? "Favourited" : "Unfavourited") : value ? "Archived" : "Unarchived";

export const en = {
  /** For dates that follow the texts; undefined is the browser's own. */
  locale: undefined as string | undefined,
  nav: { sections: "Photos sections", timeline: "Timeline", albums: "Albums" },
  sidebar: {
    favourites: "Favourites",
    archive: "Archive",
    newAlbum: "New album",
    allAlbums: "All albums",
    sharedWithMe: "Shared with me",
    albumsFailed: "The albums could not be loaded.",
  },
  /** What can be done with an album. */
  albumActions: {
    add: "Add photos",
    edit: "Edit album",
    share: "Share",
    download: "Download album",
    leave: "Leave album",
  },
  albumMenu: { open: "Open", actionsFor: (title: string): string => `Actions for ${title}` },
  news: {
    /** After a number that only a screen reader needs told what it counts. */
    spoken: "new",
    album: "New",
    count: (count: string): string => `${count} new`,
  },
  lazy: {
    loading: "Loading",
    failed: "This part could not be loaded. Reload the page and try again.",
    uploadsFailed:
      "This part could not be loaded, and your files are not uploaded yet. Reload the page, then add them again.",
    reload: "Reload",
    backToAlbums: "Back to Albums",
  },
  more: { retry: "Try again", loading: "Loading more photos" },
  timeline: {
    photos: "Photos",
    skip: "Skip to photos",
    kinds: { all: "All", photo: "Photos", video: "Videos" },
    mediaType: "Media type",
    show: "Show",
    upload: "Upload",
    select: "Select",
    loading: "Loading Photos timeline",
    grid: "Photo timeline",
    jumpToMonth: "Jump to month",
    month: (month: string, count: number): string => `${month} (${String(count)} items)`,
    loadingMonth: (month: string): string => `Loading ${month}`,
    emptyMonth: "No photos in this month.",
    loadFailed: "The timeline could not be loaded",
    monthFailed: "The month could not be loaded",
    monthsUnread: "Some months couldn't be loaded; nothing was selected",
    importExported: "Import an exported library",
    importFailed: "The import could not be opened. Try again.",
  },
  selection: {
    toolbar: "Selection",
    leave: "Leave selection",
    count: (count: number): string => `${String(count)} selected`,
    cap: (cap: number): string => `You can select up to ${String(cap)} photos`,
    addCap: (cap: number): string => `Choose up to ${String(cap)} photos at a time`,
    more: "More",
    month: (month: string): string => `Select ${month}`,
    select: "Select",
    open: "Open",
    addToAlbum: "Add to album",
    actions: { Favourite: "Favourite", Unfavourite: "Unfavourite", Archive: "Archive", Unarchive: "Unarchive" },
    photoActions: "Photo actions",
    actionsFor: (count: number): string => `Actions for ${String(count)} ${photos(count)}`,
    done: (flag: "favourite" | "archived", value: boolean, updated: number): string =>
      `${verb(flag, value)} ${String(updated)} ${photos(updated)}`,
    missing: (count: number): string => `${String(count)} ${count === 1 ? "is" : "are"} no longer available`,
    failed: (flag: "favourite" | "archived", value: boolean): string =>
      `The photos couldn't be ${verb(flag, value).toLowerCase()}`,
  },
  download: {
    label: "Download",
    nothing: "There is nothing to download.",
    starting: (coming: string): string => `Downloading ${coming}.`,
    notStarted: "Didn't start? Try again",
    tryAgain: "Try again",
    gone: "That is no longer available.",
    failed: "The download couldn't start.",
    withoutClip: "Downloaded without the motion clip, which isn't available.",
    close: "Close message",
    coming: (count: number, number: string, size: string): string =>
      `${number} ${count === 1 ? "item" : "items"}, about ${size}`,
  },
  asset: {
    from: (video: boolean, time: string): string => `${video ? "Video" : "Photo"} from ${time}`,
    fileFrom: (video: boolean, time: string): string => `${video ? "Video" : "Photo"}, file from ${time}`,
    favourite: "favourite",
    previewUnavailable: "Preview unavailable",
    /** The same within the name of a tile, after other words. */
    previewUnavailableNamed: "preview unavailable",
    previewPending: "preview not ready yet",
    fresh: "New",
    mark: "New",
  },
  empty: {
    timeline: (kind: Kind) => ({
      title: `No ${plural(kind)} yet`,
      description: `${capital(plural(kind))} will appear here when they are ready.`,
    }),
    favourites: (kind: Kind) => ({
      title: kind === "all" ? "No favourites yet" : `No ${plural(kind)} in Favourites`,
      description: `Favourite a ${singular(kind)} and it will appear here.`,
    }),
    archive: (kind: Kind) => ({
      title: kind === "all" ? "Nothing archived" : `No ${plural(kind)} in the Archive`,
      description: `Archived ${plural(kind)} appear here.`,
    }),
  },
};
