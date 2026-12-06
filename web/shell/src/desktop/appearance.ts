/** The desktop state's dock position and `preferences` as Settings > Appearance shows them. */
import type { Appearance } from "@stube/system/settings";
import type { DesktopState } from "./persist.ts";

/** Unknown stored values read as `"system"`. */
export function appearanceOf(state: DesktopState): Appearance {
  const { theme, contrast, motion } = state.preferences;
  return {
    theme: theme === "light" || theme === "dark" ? theme : "system",
    contrast: contrast === "more" ? "more" : "system",
    motion: motion === "reduced" ? "reduced" : "system",
    dock: state.dock.position,
  };
}

export function withAppearance(
  state: DesktopState,
  change: Partial<Appearance>,
): DesktopState {
  const { preferences: was, dock } = state;
  return {
    ...state,
    dock: { ...dock, position: change.dock ?? dock.position },
    preferences: {
      theme: change.theme ?? was.theme,
      contrast: change.contrast ?? was.contrast,
      motion: change.motion ?? was.motion,
    },
  };
}

/** Whether `change` touches the theme, not only the dock. */
export const changesTheme = (change: Partial<Appearance>): boolean =>
  change.theme !== undefined ||
  change.contrast !== undefined ||
  change.motion !== undefined;
