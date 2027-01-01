import { page } from "vitest/browser";
import { afterEach, describe, expect, it } from "vitest";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { albumPath } from "../../src/albums.ts";
import {
  album,
  asset,
  detailOf,
  json,
  open,
  pageOf,
  photo,
} from "../albums-helpers.ts";

const ME = "stube:core:account:00000000-0000-7000-8000-000000000001";
const SLACK = 0.5;

afterEach(async () => {
  await page.viewport(414, 896);
});

/** The owner's album, the viewer open on a Live Photo in the middle: every button it can have. */
async function openViewer(width: number, height: number): Promise<HTMLElement> {
  await page.viewport(width, height);
  open(albumPath(album(2).id), {
    detail: () =>
      json(
        detailOf(2, { owner: ME, audience: { everyone: true, accounts: [] } }),
      ),
    assets: () =>
      pageOf(
        [1, 2, 3].map((n) =>
          photo(n, {
            has_motion: true,
            taken_local: "2026-09-24 10:49:13.520108",
          }),
        ),
      ),
    other: (url) =>
      /^\/api\/photos\/v1\/assets\/[^/]+$/.test(url.pathname)
        ? json({
            id: asset(2),
            kind: "photo",
            file_name: "IMG_0002.HEIC",
            taken_local: "2026-09-24 10:49:13.520108",
            tz_offset_min: 120,
            sources: { taken: "exif" },
            camera: {
              make: "Maker",
              model: "Phone",
              lens: null,
              f_number: 1.8,
              exposure_s: 0.01,
              iso: 100,
              focal_mm: 6,
            },
            description: null,
            width: 4032,
            height: 3024,
            duration_ms: null,
          })
        : undefined,
  });
  await page.getByRole("option").nth(1).click();
  await expect
    .element(page.getByRole("button", { name: "Close" }))
    .toBeVisible();
  const found = document.querySelector<HTMLElement>("dialog.fullscreen[open]");
  if (!found) throw new Error("no viewer");
  return found;
}
const box = (dialog: HTMLElement, selector: string): DOMRect => {
  const found = dialog.querySelector(selector);
  if (!found) throw new Error(`no ${selector}`);
  return found.getBoundingClientRect();
};
const buttons = (dialog: HTMLElement) =>
  [...dialog.querySelectorAll("button")].map((button) => ({
    name: button.getAttribute("aria-label") ?? button.textContent.trim(),
    rect: button.getBoundingClientRect(),
  }));

// The last two are what Chrome leaves of 412 × 915 and 360 × 740 with its address bar.
describe.each([
  [360, 640],
  [412, 780],
  [360, 612],
])("The viewer on a phone screen of %i × %i", (width, height) => {
  it("every_button_and_the_picture_fit_without_scrolling", async () => {
    const dialog = await openViewer(width, height);

    expect(buttons(dialog).map((button) => button.name)).toEqual(
      expect.arrayContaining(["Close", "More", "Previous photo", "Next photo"]),
    );
    for (const { name, rect } of buttons(dialog)) {
      expect(rect.top, `${name} (top)`).toBeGreaterThanOrEqual(-SLACK);
      expect(rect.bottom, `${name} (bottom)`).toBeLessThanOrEqual(
        window.innerHeight + SLACK,
      );
      expect(rect.right, `${name} (right)`).toBeLessThanOrEqual(
        window.innerWidth + SLACK,
      );
    }
    expect(dialog.scrollHeight).toBeLessThanOrEqual(dialog.clientHeight + 1);
    expect(box(dialog, ".stage").height).toBeGreaterThan(200);
  });

  it("close_sits_beside_the_title", async () => {
    const dialog = await openViewer(width, height);
    const title = box(dialog, "h2");
    const close = buttons(dialog).find(
      (button) => button.name === "Close",
    )?.rect;

    expect(close?.top).toBeLessThan(title.bottom);
    expect(close?.left).toBeGreaterThanOrEqual(title.right - SLACK);
  });

  it("the_details_share_the_height_with_the_picture", async () => {
    const dialog = await openViewer(width, height);
    await page.getByRole("button", { name: "Info" }).click();
    await expect.element(page.getByText("IMG_0002.HEIC")).toBeInTheDocument();

    const stage = box(dialog, ".stage");
    const info = box(dialog, ".info");
    expect(info.top).toBeGreaterThanOrEqual(stage.bottom);
    expect(info.height).toBeGreaterThan(80);
    expect(info.bottom).toBeLessThanOrEqual(box(dialog, ".actions").top);
    for (const { name, rect } of buttons(dialog).filter(
      (button) => button.rect.height > 0 && button.name !== "Show in Files",
    ))
      expect(rect.bottom, name).toBeLessThanOrEqual(window.innerHeight + SLACK);
  });
});
