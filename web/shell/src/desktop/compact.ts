import { MediaQuery } from "svelte/reactivity";

/**
 * Whether the viewport is narrower than `--breakpoint-compact` (720 px), where the shell shows
 * one app at a time (design D15). Live; read `current` in reactive code.
 */
export const compactQuery = (): MediaQuery =>
  new MediaQuery("(max-width: 719.98px)");
