import type { Page } from "playwright";

const PAGES = [
  ["Musterdorf Waterworks", "", "Bill 4711 of 3 May 2026", "", "The garden meter reads 998.", "Please pay 84.20 EUR."],
  ["Page 2", "", "Usage in the last 12 months", "", "Kitchen and bath     41 m3", "Garden               12 m3"],
];

/** Two drawn letter pages as a phone hands them over: a JPEG and a PNG. No real letter is shown. */
export async function letterPhotos(
  page: Page,
): Promise<{ name: string; mimeType: string; buffer: Buffer }[]> {
  const drawn = await page.evaluate(
    (pages) =>
      pages.map((lines, at) => {
        const canvas = document.createElement("canvas");
        [canvas.width, canvas.height] = [600, 800];
        const pen = canvas.getContext("2d")!;
        pen.fillStyle = "#fbf9f2";
        pen.fillRect(0, 0, 600, 800);
        pen.fillStyle = "#222";
        pen.font = "34px sans-serif";
        lines.forEach((line, row) => pen.fillText(line, 50, 100 + row * 60));
        return canvas.toDataURL(at === 0 ? "image/jpeg" : "image/png").split(",")[1]!;
      }),
    PAGES,
  );
  return drawn.map((data, at) => ({
    name: at === 0 ? "IMG_0142.jpg" : "IMG_0143.png",
    mimeType: at === 0 ? "image/jpeg" : "image/png",
    buffer: Buffer.from(data, "base64"),
  }));
}
