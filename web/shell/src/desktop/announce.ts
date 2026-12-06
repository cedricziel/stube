/**
 * What the desktop's polite live region says after a window change (design D14): a window
 * opened, closed, focused, minimised, snapped or restored.
 */
import * as wm from "../wm/index.ts";

const ZONES: Record<wm.SnapZone, string> = {
  left: "snapped to the left half",
  right: "snapped to the right half",
  "top-left": "snapped to the top left quarter",
  "top-right": "snapped to the top right quarter",
  "bottom-left": "snapped to the bottom left quarter",
  "bottom-right": "snapped to the bottom right quarter",
  maximised: "maximised",
};

/**
 * The announcement for the change from `before` to `after`, or null when nothing worth saying
 * changed. `title` names a window, also one that just closed.
 */
export function announcement(
  before: wm.Desktop,
  after: wm.Desktop,
  title: (id: string) => string,
): string | null {
  const was = new Map(before.windows.map((w) => [w.id, w]));
  const is = new Map(after.windows.map((w) => [w.id, w]));
  for (const w of after.windows)
    if (!was.has(w.id)) return `${title(w.id)} window opened`;
  for (const w of before.windows)
    if (!is.has(w.id)) return `${title(w.id)} window closed`;
  for (const w of after.windows) {
    const old = was.get(w.id);
    if (!old) continue;
    if (w.minimised && !old.minimised) return `${title(w.id)} minimised`;
    if (!w.minimised && old.minimised) return `${title(w.id)} restored`;
    if (w.snapped?.zone !== old.snapped?.zone)
      return `${title(w.id)} ${w.snapped ? ZONES[w.snapped.zone] : "restored"}`;
  }
  const top = wm.focused(after)?.id;
  if (top && top !== wm.focused(before)?.id)
    return `${title(top)} window focused`;
  return null;
}
