import { en } from "./texts/en.ts";
import type { PhotosTexts } from "./texts/index.ts";

/** The media type the route filters by. */
export type MediaKind = "all" | "photo" | "video";

export interface EmptyText {
  readonly icon: "archive" | "map" | "photos";
  readonly title: string;
  readonly description: string;
}

/** What an empty view says: "All" keeps the view's own text, a kind names what is missing. */
export function emptyState(
  view: string,
  kind: MediaKind,
  texts: PhotosTexts = en,
): EmptyText {
  if (view === "archive")
    return { icon: "archive", ...texts.empty.archive(kind) };
  if (view === "favourites")
    return { icon: "photos", ...texts.empty.favourites(kind) };
  if (view === "person") return { icon: "photos", ...texts.empty.person };
  if (view === "area") return { icon: "map", ...texts.empty.area };
  return { icon: "photos", ...texts.empty.timeline(kind) };
}
