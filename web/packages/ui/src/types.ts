import type { IconName } from "@stube/tokens/icons";
import type { Snippet } from "svelte";
import type { HTMLButtonAttributes } from "svelte/elements";

export type { IconName } from "@stube/tokens/icons";

/** Control heights: `control-sm`, `control-md` (default) and `control-lg` (touch). */
export type ControlSize = "sm" | "md" | "lg";

export interface ButtonProps extends HTMLButtonAttributes {
  /** `primary` for the one main action of a view; `danger` for destructive ones. */
  variant?: "primary" | "secondary" | "quiet" | "danger";
  size?: ControlSize;
  /** Shows progress and ignores activation while an action runs; the button keeps focus. */
  loading?: boolean;
  children: Snippet;
}

export interface IconButtonProps extends Omit<
  HTMLButtonAttributes,
  "aria-label" | "children"
> {
  /** The accessible name; an icon alone names nothing. */
  label: string;
  icon: IconName;
  size?: ControlSize;
}

/** Attributes an overlay hands its trigger snippet; spread them on a `Button` or `IconButton`. */
export type TriggerProps = HTMLButtonAttributes;

export interface MenuItem {
  readonly id: string;
  readonly label: string;
  readonly icon?: IconName;
  readonly disabled?: boolean;
  /** Destructive: shown in the danger colour, after a separator from the rest. */
  readonly danger?: boolean;
  readonly onselect: () => void;
}
