import type { IconName } from "@stube/tokens/icons";
import type { Snippet } from "svelte";
import type { HTMLButtonAttributes } from "svelte/elements";
import type { Point } from "./item-menu.ts";

export type { IconName } from "@stube/tokens/icons";

/** Control heights: `control-sm`, `control-md` (default) and `control-lg` (touch). */
export type ControlSize = "sm" | "md" | "lg";

export interface ButtonProps extends HTMLButtonAttributes {
  /**
   * `primary` for the one main action of a view; `danger` for destructive ones.
   * `danger-outline` offers one without shouting; the question that follows uses `danger`.
   */
  variant?: "primary" | "secondary" | "quiet" | "danger" | "danger-outline";
  size?: ControlSize;
  /** Shows progress and ignores activation while an action runs; the button keeps focus. */
  loading?: boolean;
  children: Snippet;
}

export interface IconButtonProps extends Omit<
  HTMLButtonAttributes,
  | "aria-label"
  | "children"
  // The tooltip uses these; `tip` gives it other words.
  | "aria-describedby"
  | "onfocus"
  | "onblur"
  | "onpointerdown"
  | "onpointerenter"
  | "onpointerleave"
> {
  /** The accessible name; an icon alone names nothing. */
  label: string;
  icon: IconName;
  size?: ControlSize;
  /** The tooltip, where it should say more or less than the label. */
  tip?: string;
  /** Drawn in place of the icon, such as a person's initial. It must not be read aloud. */
  face?: Snippet | undefined;
  /** A short name shown under the icon, for touch bars. `label` must contain it. */
  caption?: string | undefined;
}

/** Attributes an overlay hands its trigger snippet; spread them on a `Button` or `IconButton`. */
export type TriggerProps = HTMLButtonAttributes;

export interface MenuItem {
  readonly id: string;
  readonly label: string;
  readonly icon?: IconName;
  /**
   * Makes the item one of a choice: a `menuitemradio`, ticked when true, in a group with the
   * items beside it that have this too. The tick takes the place of an `icon`.
   */
  readonly checked?: boolean;
  readonly disabled?: boolean;
  /** Destructive: shown in the danger colour, after a separator from the rest. */
  readonly danger?: boolean;
  /** The key that does the same without the menu, such as `F`; shown beside the label. */
  readonly hint?: string;
  /** What to show for `hint` where the keyboard prints another word, such as "Entf". */
  readonly keyLabel?: string;
  readonly onselect: () => void;
}

export interface BreadcrumbItem {
  readonly label: string;
  /** Leave out on the current page, the last crumb. */
  readonly href?: string;
}

/** A stat value: a number is locale-formatted, a string is shown as given. */
export type StatValue = number | string;

/** The sort `Table` reports to `onSortChange`; `null` means the rows keep their given order. */
export type TableSort = {
  column: string;
  direction: "ascending" | "descending";
} | null;

/** A column in `Table`; `T` is the row type. */
export interface TableColumn<T> {
  id: string;
  header: string;
  sortable?: boolean;
  align?: "start" | "end" | "center";
  /** Text cell content; the table's `cell` snippet can render a richer cell instead. */
  render: (row: T) => string;
  filter?: "text" | "number";
  priority?: number;
}

/** What `ListView` and `GridView` share; `T` is the item type. */
export interface CollectionProps<T> {
  /** Names the list for assistive technology. */
  label: string;
  items: readonly T[];
  /** A stable, unique key per item; selection is kept by key. */
  key: (item: T) => string;
  /** The text type-ahead matches; without it, type-ahead is off. */
  textOf?: ((item: T) => string) | undefined;
  /** `multiple` adds Shift ranges, `Mod`-moves, Space toggling and `Mod`+A. */
  selection?: "single" | "multiple";
  /** Keys of the selected items. */
  selected?: readonly string[];
  onselectionchange?: ((keys: readonly string[]) => void) | undefined;
  /** Enter or double-click. */
  onactivate?: ((item: T) => void) | undefined;
  /**
   * A plain Space on the focused item while it is selected, instead of toggling its selection;
   * return true when it was taken. Ctrl, Cmd or Shift with Space, and Space on an item that is
   * not selected, keep selecting.
   */
  onpreview?: ((item: T, event: KeyboardEvent) => boolean) | undefined;
  /**
   * Opens the menu of this item at that point: asked for by a right click, press and hold, the menu
   * key or Shift+F10. The item becomes the active one, and the selection stays. Return false when
   * there is nothing to offer.
   */
  onmenu?: ((item: T, at: Point) => boolean) | undefined;
  /**
   * How far the list is scrolled, in px. Bind it to keep a position: a new list opens where the
   * bound value says, for example where the same folder was left.
   */
  scrollTop?: number;
  /** A key the collection leaves alone, such as F2 or Alt+Up, with the item focus is on. */
  onkey?: ((event: KeyboardEvent, item: T | undefined) => void) | undefined;
  /**
   * Called for each rendered row with its element, for example
   * `(el, item) => ctx.dnd.draggable(el, () => payload(item), { label })`; a returned function
   * runs when the row leaves the DOM.
   */
  dragSource?: ((el: HTMLElement, item: T) => unknown) | undefined;
  /** The item keyboard focus starts on, such as the one a person came back from. */
  initialActiveKey?: string | undefined;
  /** An item to focus and scroll to as soon as it is among `items`, once for each key. */
  revealKey?: string | undefined;
  row: Snippet<[T, { selected: boolean; active: boolean }]>;
  /** Shown instead of the list when `items` is empty; usually an `EmptyState`. */
  empty?: Snippet | undefined;
  /**
   * Set while `items` is only the start of the list: whether the rest waits, is loading, or
   * failed to load. Leave it out once every item is there.
   */
  more?: "idle" | "loading" | "failed" | undefined;
  /** Load the next items: called near the end while `more` is `idle`, and by "Try again". */
  onmore?: (() => void) | undefined;
  /** Select every item, also the ones to come: called by Ctrl or Cmd+A while `more` is set. */
  onselectall?: (() => void) | undefined;
}

/** One row of `UploadPanel`. */
export interface UploadRow {
  readonly id: string;
  readonly name: string;
  /** How much the server holds, from 0 to 1. */
  readonly fraction: number;
  readonly state: "active" | "done" | "failed" | "cancelled";
  readonly error?: string | null;
  /** Shown in place of the progress bar, or of "Cancelled". */
  readonly note?: string | null;
  /** Set, from 0 to 1, while an active file is read before its first byte is sent. */
  readonly preparing?: number | null;
  /** Whether a failed row offers Retry; it does unless this says no. */
  readonly retryable?: boolean;
}

/** The eight colours for something of a person's own. The name always stands beside one. */
export const swatches = [
  "teal",
  "blue",
  "purple",
  "pink",
  "red",
  "orange",
  "green",
  "grey",
] as const;
export type Swatch = (typeof swatches)[number];

/** One tile of a `CoverGrid`. */
export interface CoverItem {
  readonly key: string;
  readonly title: string;
  /** The line under the title. */
  readonly caption?: string;
  /** The address of the cover, or null without one. */
  readonly cover: string | null;
  /** What the tile says is new. */
  readonly marker?: string | null;
}
