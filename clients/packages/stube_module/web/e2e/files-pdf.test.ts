import { chromium, type Browser, type Page } from "playwright";
import { afterAll, afterEach, beforeAll, describe, expect, it } from "vitest";
import { type Backend, startBackend } from "./backend.ts";
import { desktopPolicy, manifest } from "./desktop-host.ts";
import { filesHostPage, openFilesHost } from "./files-host.ts";
import { BUSY, INNER_DRAWN, INNER_REFUSED } from "./pdf-files.ts";
import { HOME, household } from "./pdf-household.ts";

/**
 * PDFs in a real browser with the real bundle, under the policy each document really has: the
 * header `serve.rs` sends with the desktop, and the one in the page that hosts Files in Hub.
 */
const HOSTS = ["the desktop", "Hub"] as const;
type Host = (typeof HOSTS)[number];
const gone = new Set<string>();

let browser: Browser;
let backend: Backend;
let page: Page;
let errors: string[];
let outside: string[];
let refused: string[];

beforeAll(async () => {
  const api = household(gone);
  backend = await startBackend({
    hostPage: filesHostPage(),
    desktopPolicy: desktopPolicy(),
    api: (request) => (request.path === "/api/v1/ui/manifest" ? { body: manifest() } : api(request)),
  });
  browser = await chromium.launch();
});
afterAll(async () => {
  await browser?.close();
  await backend?.close();
});
afterEach(async () => {
  gone.clear();
  await page?.context().close();
});

async function start(host: Host, size = { width: 1100, height: 760 }): Promise<void> {
  if (host === "Hub") ({ page, errors } = await openFilesHost(browser, backend, size));
  else {
    page = await browser.newPage({ viewport: size });
    errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(`${backend.origin}/app/files/folder/${HOME.id}`);
  }
  page.setDefaultTimeout(15_000);
  outside = [];
  refused = [];
  page.on("console", (message) => {
    if (/Content Security Policy/i.test(message.text())) refused.push(message.text());
  });
  await page.context().route(
    (url) => url.origin !== backend.origin,
    (request) => {
      outside.push(request.request().url());
      return request.fulfill({ body: "elsewhere" });
    },
  );
}
const row = (name: string) => page.getByRole("option").filter({ hasText: `${name}.pdf` });
/** Opens a file as a person does: with Space in the list. */
async function open(name: string): Promise<void> {
  // The list holds only the rows in view.
  await page.getByRole("option").first().waitFor();
  for (let tries = 0; tries < 20 && !(await row(name).count()); tries++) {
    await page.getByRole("option").last().hover();
    await page.mouse.wheel(0, 300);
    await page.waitForTimeout(50);
  }
  await row(name).click();
  await page.keyboard.press("Space");
}
const sheet = (number: number) => page.getByRole("region", { name: new RegExp(`^Page ${String(number)} of `) });
const drawn = (number: number) => sheet(number).locator("canvas");
const preview = () => page.locator("section.preview");
const pages = () => page.getByRole("region", { name: "Pages", exact: true });

const REFUSED = "This page could not be shown.";
/** Waits for a message and checks that a person sees all of it without scrolling. */
async function sees(text: string, { on = 1, timeout = 15_000 } = {}): Promise<void> {
  const refused = text === REFUSED;
  const message = refused ? sheet(on).getByText(text) : preview().getByText(text);
  await message.waitFor({ timeout });
  const within = async () => {
    const box = (await message.boundingBox())!;
    const view = (await (refused ? pages() : preview()).boundingBox())!;
    return box.x >= view.x && box.y >= view.y && box.x + box.width <= view.x + view.width && box.y + box.height <= view.y + view.height;
  };
  await expect.poll(within, { message: `"${text}" is in view` }).toBe(true);
}

/** The part of a page that is not white. */
const ink = (number: number): Promise<number> =>
  drawn(number).evaluate((canvas: HTMLCanvasElement) => {
    const { data } = canvas.getContext("2d")!.getImageData(0, 0, canvas.width, canvas.height);
    let dark = 0;
    for (let at = 0; at < data.length; at += 4) if (data[at]! + data[at + 1]! + data[at + 2]! < 700) dark++;
    return dark / (data.length / 4);
  });

describe.each(HOSTS)("A PDF in %s", (host) => {
  it("opens_with_space_shows_its_pages_and_closes_with_space", async () => {
    await start(host);
    await open("Ferry tickets");
    await drawn(1).waitFor();
    expect(await ink(1)).toBeGreaterThan(0.05);
    expect(await sheet(1).textContent()).toContain("the ferry leaves on 2 January");
    await page.getByText("Page 1 of 3").waitFor();

    await page.getByRole("button", { name: "Next page" }).click();
    await drawn(2).waitFor();
    await page.getByText("Page 2 of 3").first().waitFor();
    const turned = (await sheet(2).boundingBox())!;
    expect(turned.width).toBeGreaterThan(turned.height);

    await page.getByRole("button", { name: "Next page" }).click();
    await drawn(3).waitFor();
    // The tick comes from a font the file only names.
    expect(await ink(3)).toBeGreaterThan(0.001);
    expect(refused).toEqual([]);
    expect(errors).toEqual([]);
    expect(outside).toEqual([]);
    expect(await page.locator("iframe, embed, object").count()).toBe(0);

    await pages().focus();
    // One reads the PDF and one draws it; both end with the preview.
    expect(page.workers()).toHaveLength(2);
    await page.keyboard.press("Space");
    await pages().waitFor({ state: "detached" });
    await expect.poll(() => page.workers().length).toBe(0);
  });

  it("a_scan_and_text_without_its_font_are_shown", async () => {
    await start(host);
    await open("Scan");
    await drawn(1).waitFor();
    // The picture is 400 by 400 points of black.
    expect(await ink(1)).toBeGreaterThan(0.3);
    expect(await sheet(1).textContent()).toContain("你好");
    expect(refused).toEqual([]);
  });

  it("a_harmful_pdf_runs_nothing_and_leads_nowhere_by_itself", async () => {
    await start(host);
    let opened = 0;
    page.context().on("page", () => opened++);
    page.on("dialog", () => opened++);
    page.on("download", () => opened++);
    const address = page.url();
    await open("Harmful");
    await drawn(1).waitFor();
    await page.waitForTimeout(500);
    expect(await page.evaluate(() => Reflect.get(window, "pwned"))).toBeUndefined();
    expect(outside).toEqual([]);
    expect(opened).toBe(0);
    expect(refused).toEqual([]);

    // Only the web address and the bare mail address are left, and each says where it goes.
    const links = sheet(1).getByRole("button");
    expect(await links.evaluateAll((all) => all.map((link) => link.getAttribute("aria-label")))).toEqual([
      "Link to evil.example",
      "Link to sam@example.test",
    ]);
    await links.first().click();
    expect(outside).toEqual([]);
    const out = page.getByRole("link", { name: "Open evil.example" });
    await out.waitFor();
    expect(await out.getAttribute("href")).toBe("https://evil.example/pay");
    expect(await out.getAttribute("rel")).toBe("noopener noreferrer");
    // Escape closes the question first, then the preview.
    await page.keyboard.press("Escape");
    await out.waitFor({ state: "hidden" });
    await pages().waitFor();
    expect(page.url()).toBe(address);
  });
});

describe("Reading a PDF", () => {
  it.each([
    ["Protected", "This PDF is protected with a password. Download it to open it."],
    ["Broken", "This PDF is damaged, or it is not a PDF. Download it to open it."],
    ["Web page", "This PDF is damaged, or it is not a PDF. Download it to open it."],
  ])("says_why_it_cannot_show_it: %s", async (name, sentence) => {
    await start("Hub");
    await open(name);
    await page.getByRole("alert").filter({ hasText: sentence }).waitFor();
    await page.getByRole("button", { name: "Download" }).waitFor();
    expect(await page.evaluate(() => Reflect.get(window, "pwned"))).toBeUndefined();
    expect(outside).toEqual([]);
    await expect.poll(() => page.workers().length).toBe(0);
    await page.keyboard.press("Escape");
    await row(name).waitFor();
  });

  it("shows_nothing_of_a_pdf_after_access_ended", async () => {
    await start("Hub");
    await row("Ferry tickets").waitFor();
    gone.add("Ferry tickets.pdf");
    await open("Ferry tickets");
    await page.getByText("Not found").waitFor();
    expect(await page.locator("canvas").count()).toBe(0);
    expect(await page.getByText("the ferry leaves").count()).toBe(0);
    expect(page.workers()).toEqual([]);
  });

  it("keeps_only_the_pages_near_the_view", async () => {
    await start("Hub");
    await open("Handbook");
    await drawn(1).waitFor();
    for (const part of [0.3, 0.9, 0.5]) {
      await pages().evaluate((view, to) => {
        view.scrollTop = view.scrollHeight * to;
      }, part);
      await page.waitForTimeout(300);
    }
    const number = Number(/Page (\d+) of 300/.exec((await page.getByText(/^Page \d+ of 300$/).first().textContent())!)![1]);
    expect(number).toBeGreaterThan(140);
    await drawn(number).waitFor();
    expect(await sheet(number).textContent()).toContain(`Chapter ${String(number)}`);
    expect(await page.locator("canvas:not(body > canvas)").count()).toBeLessThanOrEqual(5);
  });

  it("is_sharp_fits_the_width_and_zooms_on_a_phone", async () => {
    const context = await browser.newContext({ viewport: { width: 360, height: 640 }, deviceScaleFactor: 3 });
    const phone = await context.newPage();
    // The same steps as `openFilesHost`, on a screen with three pixels to a point.
    ({ page } = await openFilesHost({ newPage: () => Promise.resolve(phone) } as unknown as Browser, backend, { width: 360, height: 640 }));
    await open("Ferry tickets");
    await drawn(1).waitFor();
    const box = (await sheet(1).boundingBox())!;
    expect(box.x).toBeGreaterThanOrEqual(0);
    expect(box.x + box.width).toBeLessThanOrEqual(360);
    expect(box.width).toBeGreaterThan(300);
    expect(await drawn(1).evaluate((canvas: HTMLCanvasElement) => canvas.width)).toBeCloseTo(box.width * 3, -1);
    for (const name of ["Previous page", "Next page", "Zoom out", "Zoom in"]) {
      const button = (await page.getByRole("button", { name }).boundingBox())!;
      expect(button.x + button.width, name).toBeLessThanOrEqual(360);
    }
    for (let at = 0; at < 5; at++) await page.getByRole("button", { name: "Zoom in" }).click();
    await expect.poll(async () => (await sheet(1).boundingBox())!.width).toBeGreaterThan(box.width * 3.9);
    await expect.poll(() => drawn(1).evaluate((canvas: HTMLCanvasElement) => canvas.width), { timeout: 10_000 }).toBeGreaterThan(box.width * 3.5);
    // A phone gives up on a page that holds too many pixels.
    const pixels = () =>
      page.evaluate(() => {
        const find = (root: ParentNode): HTMLCanvasElement[] =>
          [...root.querySelectorAll("*")].flatMap((el) => [
            ...(el instanceof HTMLCanvasElement ? [el] : []),
            ...(el.shadowRoot ? find(el.shadowRoot) : []),
          ]);
        return find(document).reduce((sum, { width, height }) => sum + width * height, 0);
      });
    expect(await pixels()).toBeLessThan(26_000_000);
    await pages().press("0");
    await expect.poll(async () => (await sheet(1).boundingBox())!.width).toBeCloseTo(box.width, 0);
  });

  it("lets_words_be_selected_where_they_are_drawn", async () => {
    await start("Hub");
    await open("Ferry tickets");
    const words = sheet(1).getByText("the ferry leaves on 2 January at 14:30 from pier 3.");
    await words.waitFor();
    const on = (await words.boundingBox())!;
    const of = (await sheet(1).boundingBox())!;
    // 655 of 842 points up, 60 of 595 from the left, as the file says.
    expect((on.x - of.x) / of.width).toBeCloseTo(60 / 595, 2);
    expect((on.y + on.height - of.y) / of.height).toBeCloseTo(1 - 652 / 842, 2);
    expect(on.width / of.width).toBeCloseTo(0.5, 1);
  });

  /** Notes how long the window stands still, from now on. */
  const watch = () =>
    page.evaluate(() => {
      const state = { longest: 0, last: performance.now() };
      Object.assign(window, { __busy: state });
      setInterval(() => {
        const now = performance.now();
        state.longest = Math.max(state.longest, now - state.last);
        state.last = now;
      }, 10);
    });
  const longest = () => page.evaluate(() => (window as unknown as { __busy: { longest: number } }).__busy.longest);

  it.each(Object.keys(BUSY))("a_busy_pdf_ends_and_leaves_the_window_usable: %s", async (name) => {
    await start("Hub");
    await watch();
    await open(`Busy, ${name}`);
    const ended = page.getByText("takes too long to show").or(page.getByText(REFUSED)).or(drawn(1));
    await ended.first().waitFor({ timeout: 40_000 });
    const stood = await longest();
    console.info(`${name}: the window stood still for ${String(Math.round(stood))} ms`);
    expect(stood).toBeLessThan(3000);
    await page.keyboard.press("Escape");
    await preview().waitFor({ state: "detached" });
    // A worker leaves after the shape it is drawing.
    await expect.poll(() => page.workers().length, { timeout: 15_000 }).toBe(0);
  });

  it.each(["one shape of many pieces", "a clip as large as that shape"])(
    "a_filled_shape_too_large_to_draw_says_so: %s",
    async (name) => {
      await start("Hub");
      await open(`Busy, ${name}`);
      await sees(REFUSED);
    },
  );

  it.each(Object.keys(INNER_REFUSED))("too_much_inside_a_page_is_refused_and_the_next_file_is_drawn: %s", async (name) => {
    await start("Hub");
    await watch();
    await open(`Inside, ${name}`);
    await sees(REFUSED);
    const stood = await longest();
    console.info(`${name}: the window stood still for ${String(Math.round(stood))} ms`);
    expect(stood).toBeLessThan(3000);
    await page.keyboard.press("Escape");
    await expect.poll(() => page.workers().length, { timeout: 15_000 }).toBe(0);
    await open("Inside, an ordinary tile");
    await drawn(1).waitFor();
    expect(await ink(1)).toBeGreaterThan(0.01);
  });

  it.each(Object.keys(INNER_DRAWN))("ordinary_tiles_and_letters_are_drawn: %s", async (name) => {
    await start("Hub");
    await open(`Inside, ${name}`);
    await drawn(1).waitFor();
    expect(await ink(1)).toBeGreaterThan(0.01);
  });

  it("the_window_draws_no_large_shape_inside_a_page", async () => {
    await start("Hub");
    await page.evaluate(() => {
      Reflect.deleteProperty(window, "OffscreenCanvas");
    });
    for (const name of ["a large shape in a tile", "a large shape in a letter", "a line in each of several tiles"]) {
      await open(`Inside, ${name}`);
      await sees(REFUSED);
      await page.keyboard.press("Escape");
      await preview().waitFor({ state: "detached" });
    }
    await open("Inside, a page of drawn letters");
    await drawn(1).waitFor();
    expect(await ink(1)).toBeGreaterThan(0.01);
  });

  it.each(HOSTS)("a_refused_page_says_so_in_the_part_in_view: %s", async (host) => {
    await start(host, { width: 1280, height: 800 });
    await open("Busy, three pages of such shapes");
    await sees(REFUSED);
    const scroll = (to: number) => pages().evaluate((view, part) => (view.scrollTop = part * view.querySelector("section")!.clientHeight), to);
    // The lower half of the page, and then the end of one page with the start of the next.
    await scroll(0.5);
    await sees(REFUSED);
    await scroll(0.75);
    await sees(REFUSED);
    const [first, second] = [(await sheet(1).getByText(REFUSED).boundingBox())!, (await sheet(2).getByText(REFUSED).boundingBox())!];
    expect(first.y + first.height).toBeLessThan(second.y);
    await scroll(0);
    await page.getByRole("button", { name: "Zoom in" }).click();
    await page.getByRole("button", { name: "Zoom in" }).click();
    await sees(REFUSED);
    await pages().evaluate((view) => (view.scrollLeft = view.scrollWidth));
    await sees(REFUSED);
  });

  it("a_line_of_the_size_of_a_refused_shape_is_drawn", async () => {
    await start("Hub");
    await open("Busy, a line as long as that shape");
    await drawn(1).waitFor();
    expect(await ink(1)).toBeGreaterThan(0.001);
  });

  it("a_browser_that_draws_in_no_worker_shows_pages_and_refuses_a_shape_of_many_pieces", async () => {
    await start("Hub");
    await page.evaluate(() => {
      Reflect.deleteProperty(window, "OffscreenCanvas");
    });
    await open("Ferry tickets");
    await drawn(1).waitFor();
    expect(await ink(1)).toBeGreaterThan(0.001);
    expect(page.workers()).toHaveLength(1);
    await page.keyboard.press("Escape");
    await open("Busy, one shape of many pieces");
    await sees(REFUSED);
    await page.keyboard.press("Escape");
    await expect.poll(() => page.workers().length).toBe(0);
  });

  it.each(["Escape", "Space"])("%s_closes_the_preview_after_a_pdf_took_too_long", async (key) => {
    await start("Hub");
    // A second of the limit lasts a moment, once the pages are there.
    await page.evaluate(() => {
      const wait = window.setInterval.bind(window);
      const quick = (tick: () => void, ms: number) =>
        ms === 1000 ? wait(() => { if (Reflect.get(window, "hurry")) tick(); }, 2) : wait(tick, ms);
      Reflect.set(window, "setInterval", quick);
    });
    await open("Busy, drawing without end");
    await pages().waitFor();
    await page.evaluate(() => Reflect.set(window, "hurry", true));
    await sees("This PDF takes too long to show.");
    await page.keyboard.press(key);
    await preview().waitFor({ state: "detached" });
  });

  it("a_page_with_drawing_without_end_is_given_up_early", async () => {
    await start("Hub");
    // Without the clock only the count of drawing steps can end the page, on a slow machine too.
    await page.evaluate(() => {
      const wait = window.setInterval.bind(window);
      Reflect.set(window, "setInterval", (tick: () => void, ms: number) => (ms === 1000 ? 0 : wait(tick, ms)));
    });
    await open("Busy, drawing without end");
    await sees(REFUSED, { timeout: 60_000 });
  }, 90_000);

  it("turns_back_over_a_page_shorter_than_the_view", async () => {
    await start("Hub", { width: 390, height: 844 });
    await row("Ferry tickets").click();
    await page.keyboard.press("Space");
    const at = (number: number) => page.getByText(`Page ${String(number)} of 3`).first().waitFor();
    const turn = (way: string) => page.getByRole("button", { name: `${way} page` }).click();
    await drawn(1).waitFor();
    await turn("Next");
    await turn("Next");
    await at(3);
    await turn("Previous");
    await at(2);
    await turn("Previous");
    await at(1);
    // Scrolling by hand counts from what is in view again.
    await turn("Next");
    await at(2);
    await pages().hover();
    await page.mouse.wheel(0, 2000);
    await at(3);
  });

  it("keeps_the_pictures_of_the_pages_while_it_zooms", async () => {
    await start("Hub");
    await open("Handbook");
    await drawn(1).waitFor();
    await pages().press("End");
    await drawn(300).waitFor();
    await sheet(300).evaluate((section) => {
      const lost = { count: 0 };
      Object.assign(window, { lost });
      new MutationObserver((changes) => {
        for (const { removedNodes } of changes) lost.count += [...removedNodes].filter((node) => node === section).length;
      }).observe(section.parentElement!, { childList: true });
    });
    for (let step = 0; step < 3; step++) await page.getByRole("button", { name: "Zoom in" }).click();
    await page.waitForTimeout(300);
    expect(await page.evaluate(() => (window as unknown as { lost: { count: number } }).lost.count)).toBe(0);
    expect(await drawn(300).count()).toBe(1);
  });
});
