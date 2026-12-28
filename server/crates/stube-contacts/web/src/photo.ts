/** The longest side of a saved picture, in pixels. It also goes to every phone. */
const SIDE = 512;

/**
 * A chosen picture as a small JPEG in a data address. Drawing it again also leaves out what
 * the file says about the place and the camera. Fails when the browser cannot show the file.
 */
export async function scaled(file: Blob) {
  const picture = await createImageBitmap(file);
  try {
    const factor = Math.min(1, SIDE / Math.max(picture.width, picture.height));
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(picture.width * factor));
    canvas.height = Math.max(1, Math.round(picture.height * factor));
    const pen = canvas.getContext("2d");
    if (!pen) throw new Error("no canvas");
    // A JPEG has no transparent parts. Without this they turn black.
    pen.fillStyle = "white";
    pen.fillRect(0, 0, canvas.width, canvas.height);
    pen.imageSmoothingQuality = "high";
    pen.drawImage(picture, 0, 0, canvas.width, canvas.height);
    const address = canvas.toDataURL("image/jpeg", 0.9);
    if (!address.startsWith("data:image/jpeg;")) throw new Error("no picture");
    return address;
  } finally {
    picture.close();
  }
}
