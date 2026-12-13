/** The media type the route filters by. */
export type MediaKind = "all" | "photo" | "video";

export interface EmptyText {
  readonly icon: "archive" | "photos";
  readonly title: string;
  readonly description: string;
}

/** What an empty view says: "All" keeps the view's own text, a kind names what is missing. */
export function emptyState(view: string, kind: MediaKind): EmptyText {
  const plural = kind === "video" ? "videos" : "photos";
  const singular = kind === "video" ? "video" : "photo";
  if (view === "archive")
    return {
      icon: "archive",
      title: kind === "all" ? "Nothing archived" : `No ${plural} in the Archive`,
      description: `Archived ${plural} appear here.`,
    };
  if (view === "favourites")
    return {
      icon: "photos",
      title: kind === "all" ? "No favourites yet" : `No ${plural} in Favourites`,
      description: `Favourite a ${singular} and it will appear here.`,
    };
  return {
    icon: "photos",
    title: `No ${plural} yet`,
    description: `${plural.charAt(0).toUpperCase()}${plural.slice(1)} will appear here when they are ready.`,
  };
}
