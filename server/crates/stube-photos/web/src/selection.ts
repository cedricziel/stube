/** The most assets one state write takes, so the most a selection holds. */
export const SELECTION_CAP = 500;

/**
 * The selected asset ids, the one a range extends from, and what was selected when that range began
 * (`base`), so that the range can grow and shrink without touching what the member selected before
 * it. Always replaced, never changed.
 */
export interface Selection {
  readonly ids: ReadonlySet<string>;
  readonly anchor: string | null;
  readonly base: ReadonlySet<string>;
}

export interface Change {
  readonly selection: Selection;
  /** True when the change would have gone past the cap, so nothing of it was applied. */
  readonly refused: boolean;
}

export const empty: Selection = {
  ids: new Set(),
  anchor: null,
  base: new Set(),
};

export const clear = (): Selection => empty;

export const has = (selection: Selection, id: string): boolean =>
  selection.ids.has(id);

/** Adds the ids whole or not at all; the anchor moves to the last one added. */
export function add(selection: Selection, added: readonly string[]): Change {
  const next = new Set(selection.ids);
  for (const id of added) next.add(id);
  if (next.size > SELECTION_CAP) return { selection, refused: true };
  return {
    selection: {
      ids: next,
      anchor: added.at(-1) ?? selection.anchor,
      base: next,
    },
    refused: false,
  };
}

export function toggle(selection: Selection, id: string): Change {
  if (!selection.ids.has(id)) return add(selection, [id]);
  const next = new Set(selection.ids);
  next.delete(id);
  return { selection: { ids: next, anchor: id, base: next }, refused: false };
}

/**
 * Keeps the ids the grid still holds; the same selection when none went. A range whose anchor went
 * has nothing to shrink back to, so what survives becomes the base of the next one.
 */
export function prune(
  selection: Selection,
  held: ReadonlySet<string>,
): Selection {
  const kept = new Set([...selection.ids].filter((id) => held.has(id)));
  const anchorKept = selection.anchor !== null && held.has(selection.anchor);
  if (
    kept.size === selection.ids.size &&
    (anchorKept || selection.anchor === null)
  ) {
    return selection;
  }
  return {
    ids: kept,
    anchor: anchorKept ? selection.anchor : null,
    base: anchorKept
      ? new Set([...selection.base].filter((id) => held.has(id)))
      : kept,
  };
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

/**
 * Selects what was selected when the range began plus the range from the anchor to the target, so
 * going back towards the anchor shortens it. A range that starts at an `anchor` other than the
 * selection's own begins from what is selected now; either way it is applied whole or not at all.
 */
export function extend(
  selection: Selection,
  ordered: readonly string[],
  target: string,
  anchor: string | null = selection.anchor,
): Change {
  const base = anchor === selection.anchor ? selection.base : selection.ids;
  const next = new Set(base);
  for (const id of rangeIds(ordered, anchor, target)) next.add(id);
  if (next.size > SELECTION_CAP) return { selection, refused: true };
  return {
    selection: { ids: next, anchor: anchor ?? target, base },
    refused: false,
  };
}

export type Coverage = "none" | "some" | "all";

/** How much of a month is selected. */
export function coverage(
  selection: Selection,
  month: readonly string[],
): Coverage {
  const picked = month.filter((id) => selection.ids.has(id)).length;
  if (picked === 0) return "none";
  return picked === month.length ? "all" : "some";
}

/** Completes a month that is not fully selected, or takes a fully selected one out. */
export function toggleMonth(
  selection: Selection,
  month: readonly string[],
): Change {
  const next = new Set(selection.ids);
  if (coverage(selection, month) === "all")
    for (const id of month) next.delete(id);
  else for (const id of month) next.add(id);
  if (next.size > SELECTION_CAP) return { selection, refused: true };
  const anchor =
    selection.anchor !== null && next.has(selection.anchor)
      ? selection.anchor
      : null;
  return { selection: { ids: next, anchor, base: next }, refused: false };
}
