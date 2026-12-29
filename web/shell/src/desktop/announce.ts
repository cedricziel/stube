/**
 * What the desktop's polite live region says after a window change (design D14): a window
 * opened, closed, focused, minimised, snapped or restored.
 */
import { texts } from "../texts/index.ts";
import * as wm from "../wm/index.ts";

/**
 * The announcement for the change from `before` to `after`, or null when nothing worth saying
 * changed. `title` names a window, also one that just closed.
 */
export function announcement(
  before: wm.Desktop,
  after: wm.Desktop,
  title: (id: string) => string,
): string | null {
  const { said } = texts();
  const was = new Map(before.windows.map((w) => [w.id, w]));
  const is = new Map(after.windows.map((w) => [w.id, w]));
  for (const w of after.windows)
    if (!was.has(w.id)) return said.opened(title(w.id));
  for (const w of before.windows)
    if (!is.has(w.id)) return said.closed(title(w.id));
  for (const w of after.windows) {
    const old = was.get(w.id);
    if (!old) continue;
    if (w.minimised && !old.minimised) return said.minimised(title(w.id));
    if (!w.minimised && old.minimised) return said.restored(title(w.id));
    if (w.snapped?.zone !== old.snapped?.zone)
      return w.snapped
        ? said.snapped(title(w.id), w.snapped.zone)
        : said.restored(title(w.id));
  }
  const top = wm.focused(after)?.id;
  if (top && top !== wm.focused(before)?.id) return said.focused(title(top));
  return null;
}
