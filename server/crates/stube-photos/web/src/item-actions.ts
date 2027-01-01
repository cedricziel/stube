import type { MenuItem } from "@stube/ui";
import { en } from "./texts/en.ts";
import type { PhotosTexts } from "./texts/index.ts";

/** What can be done with a photo or a selection: the selection bar and the menu both draw it. */
export interface ItemAction {
  readonly id: string;
  readonly label: string;
  readonly onselect: () => void;
  readonly loading?: boolean;
  readonly disabled?: boolean;
  /** The id of the words that say why it is disabled: this choice does not allow it. */
  readonly describedby?: string | undefined;
  /** A main action: it stays in the bar until all others are in "More". */
  readonly keep?: boolean;
  /** Set for an action that is a state, such as a month that is all chosen. */
  readonly pressed?: "true" | "mixed" | "false";
  /** Takes something away: last in a menu, in the danger colour. */
  readonly danger?: boolean;
  /** The key that does the same. */
  readonly hint?: string;
}

/** What `Download` lets a menu do. */
export interface DownloadControl {
  /** Its button is there. */
  readonly ready: () => boolean;
  readonly start: () => void;
}

export const menuOf = (actions: readonly ItemAction[]): MenuItem[] =>
  actions.map(({ id, label, onselect, loading, disabled, danger, hint }) => ({
    id,
    label,
    onselect,
    disabled: (disabled ?? false) || (loading ?? false),
    ...(danger ? { danger } : {}),
    ...(hint === undefined ? {} : { hint }),
  }));

/** The menu of an item offers only what this choice allows; the bar says why it does not. */
export const allowedOf = (actions: readonly ItemAction[]): ItemAction[] =>
  actions.filter((action) => action.describedby === undefined);

/** What a menu is called: of one photo, or of the whole selection it acts on. */
export const menuLabel = (selected: number, texts: PhotosTexts = en): string =>
  selected === 0
    ? texts.selection.photoActions
    : texts.selection.actionsFor(selected);

export const asksToFavourite = (event: KeyboardEvent): boolean =>
  event.key.toLowerCase() === "f" &&
  !event.ctrlKey &&
  !event.metaKey &&
  !event.altKey;
