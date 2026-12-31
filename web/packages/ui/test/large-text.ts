/** Shows the text at `scale` times its size, as Hub does for the text size of the phone. */
export function largeText(scale = 2): void {
  document.documentElement.style.setProperty("--text-scale", String(scale));
}
