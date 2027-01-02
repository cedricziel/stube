/** The texts of the Photos window in English, the language the other catalogues follow. */
type Kind = "all" | "photo" | "video";

const plural = (kind: Kind): string => (kind === "video" ? "videos" : "photos");
const singular = (kind: Kind): string => (kind === "video" ? "video" : "photo");
const capital = (word: string): string =>
  word.charAt(0).toUpperCase() + word.slice(1);

const photos = (count: number): string => (count === 1 ? "photo" : "photos");
const verb = (flag: "favourite" | "archived", value: boolean): string =>
  flag === "favourite"
    ? value
      ? "Favourited"
      : "Unfavourited"
    : value
      ? "Archived"
      : "Unarchived";

export const en = {
  /** For dates that follow the texts; undefined is the browser's own. */
  locale: undefined as string | undefined,
  nav: {
    sections: "Photos sections",
    timeline: "Timeline",
    albums: "Albums",
    people: "People",
    map: "Map",
  },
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
    /** What the button shows where there is little room; `add` is still its name. */
    addShort: "Add",
    edit: "Edit album",
    share: "Share",
    shareShort: "Share",
    download: "Download album",
    leave: "Leave album",
  },
  albumMenu: {
    open: "Open",
    actionsFor: (title: string): string => `Actions for ${title}`,
  },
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
  /** What adding photos to an album did. */
  add: {
    added: (count: number): string =>
      `Added ${String(count)} ${count === 1 ? "photo" : "photos"}.`,
    already: (count: number): string =>
      `${String(count)} ${count === 1 ? "photo was" : "photos were"} already in the album.`,
    failed: (count: number): string =>
      `${String(count)} ${count === 1 ? "photo" : "photos"} couldn't be added.`,
    nothing: "No photos were added.",
    notAdded: "The photos couldn't be added",
    notAllowed: "You can't add to that album any more",
    full: "That album is full",
  },
  more: { retry: "Try again", loading: "Loading more photos" },
  timeline: {
    photos: "Photos",
    skip: "Skip to photos",
    kinds: { all: "All", photo: "Photos", video: "Videos" },
    mediaType: "Media type",
    filter: "Filter",
    removeFilter: (name: string): string => `${name} – remove filter`,
    upload: "Upload",
    select: "Select",
    loading: "Loading Photos timeline",
    grid: "Photo timeline",
    jumpToMonth: "Jump to month",
    month: (month: string, count: number): string =>
      `${month} (${String(count)} items)`,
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
    addCap: (cap: number): string =>
      `Choose up to ${String(cap)} photos at a time`,
    more: "More",
    month: (month: string): string => `Select ${month}`,
    select: "Select",
    open: "Open",
    addToAlbum: "Add to album",
    /** On the page of a person, for photos that show somebody else. */
    notThisPerson: "Not this person",
    actions: {
      Favourite: "Favourite",
      Unfavourite: "Unfavourite",
      Archive: "Archive",
      Unarchive: "Unarchive",
    },
    photoActions: "Photo actions",
    actionsFor: (count: number): string =>
      `Actions for ${String(count)} ${photos(count)}`,
    done: (
      flag: "favourite" | "archived",
      value: boolean,
      updated: number,
    ): string => `${verb(flag, value)} ${String(updated)} ${photos(updated)}`,
    missing: (count: number): string =>
      `${String(count)} ${count === 1 ? "is" : "are"} no longer available`,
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
    from: (video: boolean, time: string): string =>
      `${video ? "Video" : "Photo"} from ${time}`,
    fileFrom: (video: boolean, time: string): string =>
      `${video ? "Video" : "Photo"}, file from ${time}`,
    favourite: "favourite",
    previewUnavailable: "Preview unavailable",
    /** The same within the name of a tile, after other words. */
    previewUnavailableNamed: "preview unavailable",
    previewPending: "preview not ready yet",
    fresh: "New",
    mark: "New",
  },
  viewer: {
    photo: "Photo",
    position: (number: number, loaded: number): string =>
      `${String(number)} of ${String(loaded)} loaded`,
    addedBy: (name: string): string => `Added by ${name}`,
    close: "Close",
    info: "Info",
    faces: "Show faces",
    hideFaces: "Hide faces",
    facesFailed: "The people in this photo could not be loaded.",
    play: "Play Live Photo",
    zoom: "Zoom",
    zoomOut: "Zoom out",
    zoomed: "Zoomed photo, use arrow keys to pan",
    favourite: "Favourite",
    archive: "Archive",
    unarchive: "Unarchive",
    archived: "Archived",
    unarchived: "Unarchived",
    addToAlbum: "Add to album",
    shareLink: "Share link",
    setCover: "Set as album cover",
    removeFromAlbum: "Remove from album",
    download: "Download original",
    downloadBoth: "Download original and motion",
    previous: "Previous photo",
    next: "Next photo",
    motion: "Live Photo",
    liveBadge: "LIVE",
    videoBadge: "Video",
    withoutClip: "Downloaded without the motion clip, which isn't available",
    downloadFailed: "The original couldn't be downloaded",
    videoFailed: "This video can't be played here",
    originalFailed: "The original can't be shown here; showing the preview",
    motionFailed: "The Live Photo can't be played here",
    favouriteFailed: "The favourite couldn't be saved",
    archiveFailed: "The photo couldn't be archived",
    unarchiveFailed: "The photo couldn't be unarchived",
  },
  details: {
    label: "Details",
    close: "Close details",
    loading: "Loading details",
    gone: "Details are no longer available",
    failed: "The details could not be loaded",
    showInFiles: "Show in Files",
    filesFailed: "Files couldn't open this file",
    date: "Date",
    camera: "Camera",
    lens: "Lens",
    settings: "Settings",
    place: "Place",
    coordinates: "Coordinates",
    description: "Description",
    size: "Size",
    file: "File",
    path: "Path",
    fileDay:
      "(no capture date; this is the day the file was added or last changed)",
    fileName: "(taken from the file name; time zone unknown)",
    unknownZone: "(time zone unknown)",
  },
  link: {
    loading: "Loading the photo",
    loadFailed: "The photo could not be loaded",
    unavailable: "This photo isn't available",
    back: "Back to Photos",
  },
  empty: {
    /** A person whose last photo went, or who was merged into another or deleted. */
    person: {
      title: "This person isn't here",
      description: "You see none of their photos at the moment.",
    },
    /** An area of the map whose photos went. */
    area: {
      title: "No photos here",
      description: "None of the photos you see were taken here.",
    },
    timeline: (kind: Kind) => ({
      title: `No ${plural(kind)} yet`,
      description: `${capital(plural(kind))} will appear here when they are ready.`,
    }),
    favourites: (kind: Kind) => ({
      title:
        kind === "all"
          ? "No favourites yet"
          : `No ${plural(kind)} in Favourites`,
      description: `Favourite a ${singular(kind)} and it will appear here.`,
    }),
    archive: (kind: Kind) => ({
      title:
        kind === "all"
          ? "Nothing archived"
          : `No ${plural(kind)} in the Archive`,
      description: `Archived ${plural(kind)} appear here.`,
    }),
  },
};
