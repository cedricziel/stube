/**
 * The window manager's state machine (design D7). Pure functions over an immutable
 * `Desktop`; the shell's Svelte components only render it. Geometry is in CSS pixels
 * relative to the desktop area, which is the viewport minus the dock band.
 */
import { tokens } from "@stube/tokens";

export interface Point {
  readonly x: number;
  readonly y: number;
}

export interface Size {
  readonly width: number;
  readonly height: number;
}

export interface Rect extends Point, Size {}

export type SnapZone =
  | "left"
  | "right"
  | "top-left"
  | "top-right"
  | "bottom-left"
  | "bottom-right"
  | "maximised";

export type DockPosition = "bottom" | "left" | "right";

/**
 * Where the pointer holds a window during a move: `x` as a fraction of the window's width,
 * `y` in pixels from its top. Measure it once at pointer down with `grabAt`.
 */
export interface Grab {
  readonly x: number;
  readonly y: number;
}

/** The edge or corner being dragged, by compass direction. */
export type ResizeEdge = "n" | "s" | "e" | "w" | "ne" | "nw" | "se" | "sw";

/** What the window manager needs from a module's bundle metadata. */
export interface AppSpec {
  readonly app: string;
  readonly multi: boolean;
  readonly defaultSize?: Size | undefined;
  readonly minSize?: Size | undefined;
  /** Where the app's window was last closed; the person's choice beats the default. */
  readonly remembered?: Rect | undefined;
}

export interface WindowState {
  readonly id: string;
  readonly app: string;
  readonly rect: Rect;
  readonly minSize: Size;
  readonly minimised: boolean;
  /** Set while the window is snapped or maximised, with the geometry to return to. */
  readonly snapped?:
    { readonly zone: SnapZone; readonly restore: Rect } | undefined;
}

export interface Desktop {
  readonly area: Size;
  /** Most recently used first. The first window that is not minimised is focused and on top. */
  readonly windows: readonly WindowState[];
  /** The window the next one cascades from. */
  readonly lastOpened?: string | undefined;
}

export type OpenResult =
  | {
      readonly outcome: "opened" | "focused";
      readonly desktop: Desktop;
      readonly id: string;
    }
  | { readonly outcome: "limit"; readonly desktop: Desktop };

// Dimension tokens have the same value in every theme.
const px = (name: keyof (typeof tokens)["light"]): number =>
  Number.parseFloat(tokens.light[name]);

export const MAX_WINDOWS = 24;
export const CASCADE = 32;
/** How much of the title bar must stay inside the area horizontally. */
export const MIN_VISIBLE = 64;
export const TITLE_BAR_HEIGHT = px("titlebar");
export const SNAP_THRESHOLD = px("snap-threshold");
/** An app that asks for at least this width, or for nothing, gets the large window. */
export const FULL_APP_WIDTH = 800;
/** A large window's size where the area has room for it, and its margin where it has not. */
export const LARGE_SIZE: Size = { width: 1050, height: 790 };
export const LARGE_MARGIN = 16;
export const DEFAULT_MIN_SIZE: Size = {
  width: px("window-min-width"),
  height: px("window-min-height"),
};

const clamp = (value: number, low: number, high: number): number =>
  Math.max(low, Math.min(value, high));

export function createDesktop(area: Size): Desktop {
  return { area, windows: [] };
}

/**
 * The desktop area's size: the viewport minus the dock band, which also holds the
 * mini-player. With the dock on the left, the shell offsets the area by the band.
 */
export function desktopArea(
  viewport: Size,
  dock: DockPosition,
  band: number,
): Size {
  return dock === "bottom"
    ? { width: viewport.width, height: Math.max(0, viewport.height - band) }
    : { width: Math.max(0, viewport.width - band), height: viewport.height };
}

/**
 * The area a window can be sized for before the desktop has been measured, such as one a link
 * opens. The saved dock position is not known yet, and the usual one is the bottom.
 */
export const initialArea = (viewport: Size): Size =>
  desktopArea(viewport, "bottom", px("dock"));

export function focused(desktop: Desktop): WindowState | undefined {
  return desktop.windows.find((w) => !w.minimised);
}

/** Opens a window for `spec`, or focuses the existing one when the app allows only one. */
export function open(desktop: Desktop, spec: AppSpec, id: string): OpenResult {
  const existing = spec.multi
    ? undefined
    : desktop.windows.find((w) => w.app === spec.app);
  if (existing || desktop.windows.some((w) => w.id === id)) {
    const target = existing?.id ?? id;
    return {
      outcome: "focused",
      desktop: focus(desktop, target),
      id: target,
    };
  }
  if (desktop.windows.length >= MAX_WINDOWS) {
    return { outcome: "limit", desktop };
  }

  const { area } = desktop;
  const minSize = spec.minSize ?? DEFAULT_MIN_SIZE;
  const { remembered } = spec;
  // Another window of the app may be sitting there, so only the first takes the place.
  const kept =
    remembered && !desktop.windows.some((w) => w.app === spec.app)
      ? remembered
      : undefined;
  const asked = remembered ?? spec.defaultSize;
  const large = !remembered && (!asked || asked.width >= FULL_APP_WIDTH);
  const { width, height } = fitSize(
    large
      ? {
          width: Math.min(LARGE_SIZE.width, area.width - 2 * LARGE_MARGIN),
          height: Math.min(LARGE_SIZE.height, area.height - 2 * LARGE_MARGIN),
        }
      : (asked ?? LARGE_SIZE),
    minSize,
    area,
  );
  const previous = (
    desktop.windows.find((w) => w.id === desktop.lastOpened) ?? focused(desktop)
  )?.rect;
  // A large window starts in the middle, a smaller one near the top left.
  const home: Point = large
    ? {
        x: Math.round((area.width - width) / 2),
        y: Math.round((area.height - height) / 2),
      }
    : { x: CASCADE, y: CASCADE };
  let at = home;
  if (previous) {
    const next = { x: previous.x + CASCADE, y: previous.y + CASCADE };
    const fitsX = next.x + width <= area.width;
    const fitsY = next.y + height <= area.height;
    // A large window has little room below it, so it can step sideways only.
    if (large) at = { x: fitsX ? next.x : home.x, y: fitsY ? next.y : home.y };
    else if (fitsX && fitsY) at = next;
  }
  at = kept ?? at;
  const rect = {
    x: clamp(at.x, 0, Math.max(0, area.width - width)),
    y: clamp(at.y, 0, Math.max(0, area.height - height)),
    width,
    height,
  };
  const window: WindowState = {
    id,
    app: spec.app,
    rect,
    minSize,
    minimised: false,
  };
  return {
    outcome: "opened",
    desktop: {
      ...desktop,
      windows: [window, ...desktop.windows],
      lastOpened: id,
    },
    id,
  };
}

/** Raises a window, restoring it if it was minimised. */
export function focus(desktop: Desktop, id: string): Desktop {
  const target = desktop.windows.find((w) => w.id === id);
  if (!target) return desktop;
  return {
    ...desktop,
    windows: [
      { ...target, minimised: false },
      ...desktop.windows.filter((w) => w !== target),
    ],
  };
}

export function close(desktop: Desktop, id: string): Desktop {
  return { ...desktop, windows: desktop.windows.filter((w) => w.id !== id) };
}

export function minimise(desktop: Desktop, id: string): Desktop {
  return update(desktop, id, (w) => ({ ...w, minimised: true }));
}

/**
 * Maximises a window, or returns a maximised one to its geometry from before it was
 * snapped or maximised.
 */
export function toggleMaximise(desktop: Desktop, id: string): Desktop {
  return update(focus(desktop, id), id, (w) =>
    w.snapped?.zone === "maximised"
      ? free(w, w.snapped.restore)
      : snapTo(w, "maximised", desktop.area),
  );
}

/** Returns a snapped or maximised window to its geometry from before. */
export function unsnap(desktop: Desktop, id: string): Desktop {
  return update(desktop, id, (w) =>
    w.snapped ? free(w, w.snapped.restore) : w,
  );
}

/** Snaps a window to `zone` from the keyboard or the window menu. */
export function snap(desktop: Desktop, id: string, zone: SnapZone): Desktop {
  return update(focus(desktop, id), id, (w) => snapTo(w, zone, desktop.area));
}

/**
 * Moves a window by `delta` from the keyboard, keeping the title bar reachable. Like a drag, a
 * snapped or maximised window gets its previous size back.
 */
export function nudge(desktop: Desktop, id: string, delta: Point): Desktop {
  return update(desktop, id, (w) => {
    const { width, height } = w.snapped?.restore ?? w.rect;
    const rect = {
      x: w.rect.x + delta.x,
      y: w.rect.y + delta.y,
      width,
      height,
    };
    return free(w, reachable(rect, desktop.area));
  });
}

/** Grows or shrinks a window's bottom-right corner by `delta` from the keyboard. */
export function grow(desktop: Desktop, id: string, delta: Point): Desktop {
  const rect = desktop.windows.find((w) => w.id === id)?.rect;
  if (!rect) return desktop;
  return resize(desktop, id, "se", {
    x: rect.x + rect.width + delta.x,
    y: rect.y + rect.height + delta.y,
  });
}

/** Where `pointer` holds the window, for the `move` calls of one drag. */
export function grabAt(desktop: Desktop, id: string, pointer: Point): Grab {
  const rect = desktop.windows.find((w) => w.id === id)?.rect;
  if (!rect) return { x: 0, y: 0 };
  return {
    x: clamp((pointer.x - rect.x) / rect.width, 0, 1),
    y: pointer.y - rect.y,
  };
}

/**
 * Moves a window so `grab` stays under `pointer`, keeping the title bar reachable. A
 * snapped or maximised window gets its previous size back first.
 */
export function move(
  desktop: Desktop,
  id: string,
  pointer: Point,
  grab: Grab,
): Desktop {
  return update(desktop, id, (w) => {
    const { width, height } = w.snapped?.restore ?? w.rect;
    const rect = {
      x: pointer.x - grab.x * width,
      y: pointer.y - grab.y,
      width,
      height,
    };
    return free(w, reachable(rect, desktop.area));
  });
}

/** The zone a drag released at `pointer` snaps to, if any; the shell previews it while dragging. */
export function snapZone(area: Size, pointer: Point): SnapZone | undefined {
  const horizontal =
    pointer.x <= SNAP_THRESHOLD
      ? "left"
      : pointer.x >= area.width - SNAP_THRESHOLD
        ? "right"
        : undefined;
  const vertical =
    pointer.y <= SNAP_THRESHOLD
      ? "top"
      : pointer.y >= area.height - SNAP_THRESHOLD
        ? "bottom"
        : undefined;
  if (!horizontal) return vertical === "top" ? "maximised" : undefined;
  return vertical ? `${vertical}-${horizontal}` : horizontal;
}

/** The rectangle a window would fill if a drag were released at `pointer`, for the preview. */
export function snapPreview(area: Size, pointer: Point): Rect | undefined {
  const zone = snapZone(area, pointer);
  return zone && zoneRect(zone, area);
}

/** Ends a move: snaps the window if the pointer is in a snap zone. */
export function release(desktop: Desktop, id: string, pointer: Point): Desktop {
  const zone = snapZone(desktop.area, pointer);
  return zone
    ? update(desktop, id, (w) => snapTo(w, zone, desktop.area))
    : desktop;
}

/**
 * Drags `edge` to `pointer`, keeping the edge inside the area and the title bar
 * reachable. The minimum size wins when the area is too small for it.
 */
export function resize(
  desktop: Desktop,
  id: string,
  edge: ResizeEdge,
  pointer: Point,
): Desktop {
  const { area } = desktop;
  return update(desktop, id, (w) => {
    const { rect, minSize } = w;
    let left = rect.x;
    let top = rect.y;
    let right = rect.x + rect.width;
    let bottom = rect.y + rect.height;
    if (edge.includes("w")) {
      left = Math.min(
        Math.max(pointer.x, 0),
        right - minSize.width,
        area.width - MIN_VISIBLE,
      );
    }
    if (edge.includes("e")) {
      right = Math.max(
        Math.min(pointer.x, area.width),
        left + minSize.width,
        MIN_VISIBLE,
      );
    }
    if (edge.includes("n")) {
      top = Math.min(Math.max(pointer.y, 0), bottom - minSize.height);
    }
    if (edge.includes("s")) {
      bottom = Math.max(Math.min(pointer.y, area.height), top + minSize.height);
    }
    return free(w, {
      x: left,
      y: top,
      width: right - left,
      height: bottom - top,
    });
  });
}

/** Applies a new desktop area: snapped windows refill their zone, the others shrink and move back in. */
export function setArea(desktop: Desktop, area: Size): Desktop {
  return applyArea(desktop, area, fit);
}

/**
 * Like `setArea`, but every window ends up fully inside the area, for a restored layout or a
 * browser that became smaller.
 */
export function contain(desktop: Desktop, area: Size): Desktop {
  return applyArea(desktop, area, inside);
}

function applyArea(
  desktop: Desktop,
  area: Size,
  place: (rect: Rect, minSize: Size, area: Size) => Rect,
): Desktop {
  return {
    ...desktop,
    area,
    windows: desktop.windows.map((w) =>
      w.snapped
        ? {
            ...w,
            rect: zoneRect(w.snapped.zone, area),
            snapped: {
              zone: w.snapped.zone,
              restore: place(w.snapped.restore, w.minSize, area),
            },
          }
        : { ...w, rect: place(w.rect, w.minSize, area) },
    ),
  };
}

function update(
  desktop: Desktop,
  id: string,
  change: (w: WindowState) => WindowState,
): Desktop {
  return {
    ...desktop,
    windows: desktop.windows.map((w) => (w.id === id ? change(w) : w)),
  };
}

function free(w: WindowState, rect: Rect): WindowState {
  return { ...w, rect, snapped: undefined };
}

function snapTo(w: WindowState, zone: SnapZone, area: Size): WindowState {
  return {
    ...w,
    rect: zoneRect(zone, area),
    snapped: { zone, restore: w.snapped?.restore ?? w.rect },
  };
}

function zoneRect(zone: SnapZone, area: Size): Rect {
  if (zone === "maximised") return { x: 0, y: 0, ...area };
  const half = Math.floor(area.width / 2);
  const middle = Math.floor(area.height / 2);
  const left = zone.endsWith("left");
  const x = left ? 0 : half;
  const width = left ? half : area.width - half;
  if (zone === "left" || zone === "right") {
    return { x, y: 0, width, height: area.height };
  }
  const top = zone.startsWith("top");
  return {
    x,
    y: top ? 0 : middle,
    width,
    height: top ? middle : area.height - middle,
  };
}

/** Keeps the title bar fully inside the area vertically and partly inside horizontally. */
function reachable(rect: Rect, area: Size): Rect {
  const visible = Math.min(MIN_VISIBLE, rect.width);
  return {
    ...rect,
    x: clamp(rect.x, visible - rect.width, area.width - visible),
    y: clamp(rect.y, 0, Math.max(0, area.height - TITLE_BAR_HEIGHT)),
  };
}

/** Shrinks a size to the area, but never below the minimum. */
function fitSize(size: Size, minSize: Size, area: Size): Size {
  return {
    width: Math.max(minSize.width, Math.min(size.width, area.width)),
    height: Math.max(minSize.height, Math.min(size.height, area.height)),
  };
}

function fit(rect: Rect, minSize: Size, area: Size): Rect {
  return reachable({ ...rect, ...fitSize(rect, minSize, area) }, area);
}

function inside(rect: Rect, minSize: Size, area: Size): Rect {
  const size = fitSize(rect, minSize, area);
  return {
    x: clamp(rect.x, 0, Math.max(0, area.width - size.width)),
    y: clamp(rect.y, 0, Math.max(0, area.height - size.height)),
    ...size,
  };
}
