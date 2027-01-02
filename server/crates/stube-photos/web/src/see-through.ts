/** Side of the small copy that is looked at, in pixels. */
const SIDE = 64;

/**
 * Whether a picture needs a light ground to be seen on the dark one of the viewer: parts of it are
 * transparent, and what is drawn on them is dark, as in a scan or a logo with black lines.
 */
export function needsLightGround(image: HTMLImageElement): boolean {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = SIDE;
  const copy = canvas.getContext("2d", { willReadFrequently: true });
  if (!copy) return false;
  let pixels: Uint8ClampedArray;
  try {
    // Thin lines would fall between the pixels of a quick copy.
    copy.imageSmoothingQuality = "high";
    copy.drawImage(image, 0, 0, SIDE, SIDE);
    pixels = copy.getImageData(0, 0, SIDE, SIDE).data;
  } catch {
    // An image that failed, or from another origin, cannot be read.
    return false;
  }
  let clear = false;
  let drawn = 0;
  let light = 0;
  for (let at = 0; at < pixels.length; at += 4) {
    const [r = 0, g = 0, b = 0, alpha = 255] = pixels.subarray(at, at + 4);
    if (alpha < 250) clear = true;
    drawn += alpha;
    light += ((0.2126 * r + 0.7152 * g + 0.0722 * b) / 255) * alpha;
  }
  return clear && light <= drawn / 2;
}
