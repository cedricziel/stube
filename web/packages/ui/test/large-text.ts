/** Doubles the text, as the text size of a phone does in its web view. */
export function largeText(): void {
  const root = document.documentElement;
  for (const name of ["title", "body", "label", "meta", "display", "heading"]) {
    const font = getComputedStyle(root).getPropertyValue(`--type-${name}`);
    root.style.setProperty(
      `--type-${name}`,
      font.replace(/([\d.]+)px/, (_, size) => `${String(2 * Number(size))}px`),
    );
  }
}
