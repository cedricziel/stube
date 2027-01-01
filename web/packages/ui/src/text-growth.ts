/**
 * How much larger than usual the text is, by the browser's own font or an app's setting; at least
 * 1. A width where a layout changes goes up with it, so that large text gets the layout of a
 * smaller window.
 */
export function textGrowth(): number {
  const style = getComputedStyle(document.documentElement);
  return Math.max(
    1,
    parseFloat(style.fontSize) / 16 || 1,
    parseFloat(style.getPropertyValue("--text-scale")) || 1,
  );
}
