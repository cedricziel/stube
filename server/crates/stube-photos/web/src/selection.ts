/** The most assets one state write takes, so the most a selection holds. */
export const SELECTION_CAP = 500;

/** The selected asset ids, and the one a range extends from. Always replaced, never changed. */
export interface Selection {
  readonly ids: ReadonlySet<string>;
  readonly anchor: string | null;
}

export interface Change {
  readonly selection: Selection;
  /** True when the change would have gone past the cap, so nothing of it was applied. */
  readonly refused: boolean;
}

export const empty: Selection = { ids: new Set(), anchor: null };

export const clear = (): Selection => empty;

export const has = (selection: Selection, id: string): boolean => selection.ids.has(id);

/** Adds the ids whole or not at all; the anchor moves to the last one added. */
export function add(selection: Selection, added: readonly string[]): Change {
  const next = new Set(selection.ids);
  for (const id of added) next.add(id);
  if (next.size > SELECTION_CAP) return { selection, refused: true };
  const last = added.at(-1);
  return { selection: { ids: next, anchor: last ?? selection.anchor }, refused: false };
}

export function toggle(selection: Selection, id: string): Change {
  if (!selection.ids.has(id)) return add(selection, [id]);
  const next = new Set(selection.ids);
  next.delete(id);
  return { selection: { ids: next, anchor: id }, refused: false };
}

/** Keeps the ids the grid still holds; the same selection when none went. */
export function prune(selection: Selection, held: ReadonlySet<string>): Selection {
  const kept = [...selection.ids].filter((id) => held.has(id));
  const anchor = selection.anchor !== null && held.has(selection.anchor) ? selection.anchor : null;
  if (kept.length === selection.ids.size && anchor === selection.anchor) return selection;
  return { ids: new Set(kept), anchor };
}

/** The ids from the anchor to the target, in grid order whichever comes first. */
export function rangeIds(
  ordered: readonly string[],
  anchor: string | null,
  target: string,
): string[] {
  const from = anchor === null ? -1 : ordered.indexOf(anchor);
  const to = ordered.indexOf(target);
  if (from < 0 || to < 0) return [target];
  return ordered.slice(Math.min(from, to), Math.max(from, to) + 1);
}

/** Adds the range from the anchor to the target; the anchor stays, so the next range starts there too. */
export function extend(selection: Selection, ordered: readonly string[], target: string): Change {
  const change = add(selection, rangeIds(ordered, selection.anchor, target));
  if (change.refused) return change;
  return { selection: { ids: change.selection.ids, anchor: selection.anchor ?? target }, refused: false };
}

export type Coverage = "none" | "some" | "all";

/** How much of a month is selected. */
export function coverage(selection: Selection, month: readonly string[]): Coverage {
  const picked = month.filter((id) => selection.ids.has(id)).length;
  if (picked === 0) return "none";
  return picked === month.length ? "all" : "some";
}

/** Completes a month that is not fully selected, or takes a fully selected one out. */
export function toggleMonth(selection: Selection, month: readonly string[]): Change {
  if (coverage(selection, month) !== "all") {
    const change = add(selection, month);
    if (change.refused) return change;
    return { selection: { ids: change.selection.ids, anchor: selection.anchor ?? month.at(-1) ?? null }, refused: false };
  }
  const next = new Set(selection.ids);
  for (const id of month) next.delete(id);
  const anchor = selection.anchor !== null && next.has(selection.anchor) ? selection.anchor : null;
  return { selection: { ids: next, anchor }, refused: false };
}
