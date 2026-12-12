/** A per-account flag the viewer changes on the asset on screen. */
export type StateFlag = "favourite" | "archived";

/**
 * Whether a confirmed change takes the asset out of the view the timeline shows. Only such a
 * change moves the viewer on to a neighbour; an asset that goes for any other reason closes it.
 */
export function leavesView(view: string, change: { flag: StateFlag; value: boolean }): boolean {
  return view === "favourites" && change.flag === "favourite" && !change.value;
}
