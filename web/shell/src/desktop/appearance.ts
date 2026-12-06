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
  { dock, ...preferences }: Partial<Appearance>,
): DesktopState {
  return {
    ...state,
    dock: { ...state.dock, position: dock ?? state.dock.position },
    preferences: { ...state.preferences, ...preferences },
  };
}
