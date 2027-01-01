/** The saves of a note as sittings (notes-daily-use design D7): every save stays, and the list is short. */
import type { SavedVersion } from "./api.ts";

/** Saves of one person with less time than this between them are one sitting. */
export const GAP_MS = 30 * 60_000;

/** An earlier save, or the present contents, which have no number and cannot be restored. */
export type Save = Omit<SavedVersion, "version" | "replaced_at"> & {
  readonly version?: number;
  readonly replaced_at?: string;
};

export interface Sitting {
  /** Newest first; never empty. */
  readonly saves: readonly Save[];
  /** The save before it: the text the person began with. */
  readonly before: Save | undefined;
  /** All of its saves are here. Otherwise neither its beginning nor its count is known. */
  readonly whole: boolean;
}

/** Sittings of `saves`, newest first. `more` says that older saves are not here yet. */
export function sittings(saves: readonly Save[], more: boolean): Sitting[] {
  const groups: Save[][] = [];
  for (const save of saves) {
    const group = groups.at(-1);
    const later = group?.at(-1);
    if (group && later && together(save, later)) group.push(save);
    else groups.push([save]);
  }
  return groups.map((group, at) => ({
    saves: group,
    before: groups[at + 1]?.[0],
    whole: !more || at < groups.length - 1,
  }));
}

function together(save: Save, later: Save): boolean {
  if (
    !save.saved_at ||
    !later.saved_at ||
    !save.saved_by ||
    save.saved_by !== later.saved_by
  )
    return false;
  return Date.parse(later.saved_at) - Date.parse(save.saved_at) < GAP_MS;
}
