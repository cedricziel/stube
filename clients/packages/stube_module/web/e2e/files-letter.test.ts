import { chromium, type Browser, type Page } from "playwright";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { type Api, type Backend, SESSION, startBackend } from "./backend.ts";
import { filesHostPage, openFilesHost } from "./files-host.ts";

/**
 * The text of a letter is another person's. These tests show it with the real bundle in a real
 * browser under the policy of the page that hosts Files, and watch what the browser asks for.
 */
const uuid = "0190aa00-0000-7000-8000-000000000001";
const LETTER = {
  id: `stube:files:file:${uuid}`,
  kind: "file",
  name: "Letter.docx",
  size: 1000,
  media_type: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
  modified_at: "2026-12-01T10:00:00Z",
  modified_by: SESSION.account_id,
  version: 1,
  origin: "managed",
  blake3: null,
  available: true,
};
let text: unknown;
const api: Api = ({ path }) => {
  const { pathname } = new URL(path, "http://stube.test");
  if (pathname === `/api/files/v1/nodes/${uuid}`) return { body: LETTER };
  if (pathname === `/api/files/v1/files/${uuid}/text`) return { body: text };
  if (pathname === "/api/v1/settings/files") return { body: { account: {} } };
  return pathname.startsWith("/api/") ? { body: { items: [], next_cursor: null, state: "s1" } } : undefined;
};

const HARMFUL = [
  '<script>window.pwned = 1</script><img src="https://evil.example/pixel.png" onerror="window.pwned = 1">',
  '<style>@import "https://evil.example/style.css"; * { display: none }</style>',
  "https://evil.example/login",
  "![Beach](https://evil.example/beach.png) [Sign in](javascript:window.pwned=1)",
];

describe("A letter in a real browser under the host's policy", () => {
  let browser: Browser;
  let backend: Backend;
  let page: Page;
  let errors: string[];
  /** Every address the browser asked for outside the server. */
  let outside: string[];

  beforeAll(async () => {
    backend = await startBackend({ hostPage: filesHostPage({ route: `/file/${LETTER.id}` }), api });
    browser = await chromium.launch();
  });
  afterAll(async () => {
    await browser?.close();
    await backend?.close();
  });
  afterEach(async () => {
    await page?.context().close();
  });

  async function open(blocks: unknown[], truncated: boolean, width = 820): Promise<void> {
    text = { blocks, truncated };
    outside = [];
    ({ page, errors } = await openFilesHost(browser, backend, { width, height: 560 }));
    await page.context().route(
      (url) => url.origin !== backend.origin,
      (route) => {
        outside.push(route.request().url());
        return route.fulfill({ body: "elsewhere" });
      },
    );
    await page.getByRole("article").waitFor();
  }

  it("a_harmful_letter_runs_and_loads_nothing", async () => {
    await open(
      [
        ...HARMFUL.map((text) => ({ kind: "paragraph", text })),
        ...HARMFUL.map((text) => ({ kind: "heading", level: 1, text })),
        ...HARMFUL.map((text) => ({ kind: "item", level: 1, text })),
        { kind: "table", rows: [HARMFUL] },
      ],
      false,
    );
    await page.waitForTimeout(500);

    expect(outside).toEqual([]);
    expect(errors).toEqual([]);
    expect(await page.evaluate(() => Reflect.get(window, "pwned"))).toBeUndefined();
    const letter = page.getByRole("article");
    for (const words of HARMFUL) expect(await letter.getByText(words, { exact: true }).count()).toBe(4);
    const attributes = await letter.evaluate((el) =>
      [...el.querySelectorAll("*")].flatMap((child) => child.getAttributeNames()).filter((name) => name !== "class"),
    );
    expect(attributes).toEqual([]);
  });

  it("a_cut_letter_says_so_and_fits_a_phone", async () => {
    await open(
      [
        ...Array.from({ length: 500 }, (_, at) => ({ kind: "paragraph", text: `Paragraph ${String(at)}` })),
        { kind: "table", rows: [Array.from({ length: 6 }, (_, at) => `Averylongwordinacolumn${String(at)}`)] },
      ],
      true,
      390,
    );
    await page.getByText("you see its beginning").waitFor();
    await page.getByText("Paragraph 499").waitFor();
    const end = page.getByText("The document goes on here.");
    await end.scrollIntoViewIfNeeded();
    const [article, last] = await Promise.all([page.getByRole("article").boundingBox(), end.boundingBox()]);
    expect(last!.y).toBeGreaterThanOrEqual(article!.y + article!.height);
    expect(article!.width).toBeLessThanOrEqual(390);
    const outsideOfPage = await page.getByRole("article").evaluate((el) => [...el.querySelectorAll("td")].filter((cell) => cell.getBoundingClientRect().right > el.getBoundingClientRect().right).length);
    expect(outsideOfPage).toBe(0);
  });
});
