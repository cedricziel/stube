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
