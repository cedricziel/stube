import type { TimelineAsset } from "./timeline.ts";

/** A per-account flag the viewer changes on the asset on screen. */
export type StateFlag = "favourite" | "archived";

/**
 * Whether a confirmed change takes the asset out of the view the timeline shows. Only such a
 * change moves the viewer on to a neighbour; an asset that goes for any other reason closes it.
 * Archiving in Favourites, and unfavouriting in the Archive view, leave the asset where it is.
 * An album holds its photos whatever their flags are, so no change takes one out of it.
 */
export function leavesView(
  view: string,
  change: { flag: StateFlag; value: boolean },
): boolean {
  if (view === "album") return false;
  if (change.flag === "archived")
    return (
      (view === "timeline" && change.value) ||
      (view === "archive" && !change.value)
    );
  return view === "favourites" && !change.value;
}

/**
 * The value `flag` has on `item` as the list says it, or undefined when it does not say. A
 * list that does not carry `archived` still tells by its view: the timeline holds only assets
 * that are not archived, the Archive view only archived ones; Favourites mixes both. An album
 * mixes both too, so it never tells by its view.
 */
export function knownValue(
  item: TimelineAsset,
  view: string,
  flag: StateFlag,
): boolean | undefined {
  if (flag === "favourite") return item.favourite;
  if (view === "album") return item.archived;
  if (item.archived !== undefined) return item.archived;
  if (view === "timeline") return false;
  if (view === "archive") return true;
  return undefined;
}
