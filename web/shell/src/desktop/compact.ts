import { MediaQuery } from "svelte/reactivity";

/** Narrower than `--breakpoint-compact` (720 px): one app at a time (design D15). */
export const COMPACT_MEDIA = "(max-width: 719.98px)";

/**
 * The window area while the shell starts in compact mode. A phone's screen never sets the area,
 * so windows opened there get the geometry they would get on a desktop.
 */
export const COMPACT_AREA = { width: 1280, height: 800 };

/** Whether the shell is in compact mode, live; read `current` in reactive code. */
export const compactQuery = (): MediaQuery => new MediaQuery(COMPACT_MEDIA);
