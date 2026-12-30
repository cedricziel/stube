/** The texts of the Photos window in English, the language the other catalogues follow. */
type Kind = "all" | "photo" | "video";

const plural = (kind: Kind): string => (kind === "video" ? "videos" : "photos");
const singular = (kind: Kind): string => (kind === "video" ? "video" : "photo");
const capital = (word: string): string => word.charAt(0).toUpperCase() + word.slice(1);

export const en = {
  nav: { sections: "Photos sections", timeline: "Timeline", albums: "Albums" },
  sidebar: {
    favourites: "Favourites",
    archive: "Archive",
    newAlbum: "New album",
    allAlbums: "All albums",
    sharedWithMe: "Shared with me",
    albumsFailed: "The albums could not be loaded.",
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
  more: { retry: "Try again", loading: "Loading more photos" },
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
