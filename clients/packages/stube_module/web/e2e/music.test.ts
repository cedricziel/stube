import { chromium } from "playwright";
import { expect, test } from "vitest";
import { startBackend } from "./backend.ts";
import { openFilesHost } from "./files-host.ts";
import { moduleHost } from "./module-host.ts";

const API = "/api/music/v1";
const uuid = (n: number) => `0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`;
const id = (kind: string, n: number) => `stube:music:${kind}:${uuid(n)}`;
const album = (n: number) => ({ id: id("album", n), title: `Album ${n}`, year: 1990 + (n % 30), compilation: false, track_count: 1, duration_ms: 1000, artwork: n === 2 ? null : id("artwork", n) });
const refused = { status: 403, body: { title: "Access revoked", status: 403 }, type: "application/problem+json" };

test("shows the covers of albums inside Hub, and of the album that plays", async () => {
  let revoked = false;
  const app = moduleHost("music");
  const picture = '<svg xmlns="http://www.w3.org/2000/svg" width="300" height="300"><rect width="300" height="300" fill="teal"/></svg>';
  const backend = await startBackend({ hostPage: app.page, api: ({ path }) => {
    const asset = app.asset(path);
    if (asset) return asset;
    if (revoked) return refused;
    const { pathname, searchParams } = new URL(path, "http://stube.test");
    if (pathname.startsWith(`${API}/artwork/`)) return { body: Buffer.from(picture), type: "image/svg+xml" };
    if (pathname === `${API}/albums`) {
      const from = Number(searchParams.get("cursor") ?? 0);
      const items = Array.from({ length: 50 }, (_, n) => album(from + n + 1));
      return { body: { items, next_cursor: from < 100 ? String(from + 50) : null } };
    }
    if (pathname === `${API}/albums/${id("album", 1)}`)
      return { body: { ...album(1), discs: [{ number: 1, subtitle: null, tracks: [{ id: id("track", 1), title: "Moss", track_number: 1, duration_ms: 1000, artists: [] }] }] } };
    return undefined;
  }});
  const covers = () => backend.requests.filter(({ path }) => path.startsWith(`${API}/artwork/`)).map(({ path }) => path.slice(`${API}/artwork/`.length));
  const browser = await chromium.launch();
  try {
    const { page, errors } = await openFilesHost(browser, backend, { width: 360, height: 740 });
    const first = page.getByRole("button", { name: "Album 1 1991" });
    await first.waitFor({ timeout: 5000 });
    const drawn = (img: Element) => (img as HTMLImageElement).decode().then(() => (img as HTMLImageElement).naturalWidth);
    expect(await first.locator("img").evaluate(drawn)).toBe(300);
    expect(await page.getByRole("button", { name: "Album 2 1992" }).locator("img").count()).toBe(0);
    expect(covers()).toContain(`${id("artwork", 1)}?size=300`);
    // Only what is near the screen is loaded.
    expect(covers()).not.toContain(`${id("artwork", 50)}?size=300`);
    await page.getByRole("button", { name: "Album 50 " }).scrollIntoViewIfNeeded();
    await page.getByRole("button", { name: "Album 100 " }).scrollIntoViewIfNeeded({ timeout: 5000 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(360);

    await first.click();
    await page.getByRole("heading", { name: "Album 1" }).waitFor({ timeout: 5000 });
    const large = page.locator('img[src*="size=600"]');
    expect(await large.evaluate(drawn)).toBe(300);
    await page.getByRole("button", { name: "Play album" }).click();
    expect(await page.getByRole("region", { name: "Player" }).locator("img").evaluate(drawn)).toBe(300);
    expect(covers()).toEqual(expect.arrayContaining([`${id("artwork", 1)}?size=600`, `${id("artwork", 1)}?size=128`]));

    revoked = true;
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await page.getByText("Access revoked").waitFor({ timeout: 5000 });
    expect(await large.count()).toBe(0);
    expect(errors).toEqual([]);
  } finally {
    await browser.close();
    await backend.close();
  }
});
