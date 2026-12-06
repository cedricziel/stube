/** The browser baseline (design, Browser baseline): import maps are what modules need first. */
export function browserSupported(script: {
  supports?: (type: string) => boolean;
}): boolean {
  return script.supports?.("importmap") ?? false;
}
