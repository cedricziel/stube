/**
 * Somebody has zoomed in with two fingers and moves the window on purpose, so nothing should follow
 * what is seen. Less than the whole width is seen then. `scale` does not tell: Safari raises it for
 * its page zoom too, which people use for larger text.
 */
export const zoomedIn = (seen: VisualViewport): boolean =>
  seen.width * 1.01 < document.documentElement.clientWidth;
