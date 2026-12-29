import { chromium, type Browser, type Page } from "playwright";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it } from "vitest";
import { type Api, type Backend, SESSION, startBackend } from "./backend.ts";
import { filesHostPage, openFilesHost, type Posted } from "./files-host.ts";

/**
 * A note is text another person may have written. These tests open it with the real bundle under
 * the policy of the page that hosts Files, which has the shell's `script-src`, `img-src` and
 * `connect-src` (`serve.rs`, `host_page.dart`), and watch what the browser does.
 */
const uuid = "0190aa00-0000-7000-8000-000000000001";
const NOTE = {
  id: `stube:files:file:${uuid}`,
  kind: "file",
  name: "Hello.md",
  size: 1000,
  media_type: "text/markdown",
  modified_at: "2026-12-01T10:00:00Z",
  modified_by: SESSION.account_id,
  version: 1,
  origin: "managed",
  blake3: null,
  available: true,
};
let text = "";
const api: Api = ({ path }) => {
  const { pathname } = new URL(path, "http://stube.test");
  if (pathname === `/api/files/v1/nodes/${uuid}`) return { body: NOTE };
  if (pathname === `/api/files/v1/files/${uuid}/content`) return { type: "text/markdown", body: text };
  if (pathname === "/api/v1/settings/files") return { body: { account: {} } };
  return pathname.startsWith("/api/") ? { body: { items: [], next_cursor: null, state: "s1" } } : undefined;
};

let browser: Browser;
let backend: Backend;
let page: Page;
let errors: string[];
let posted: Posted[];
/** Every address the browser asked for outside the server, by any page. */
let outside: string[];

beforeAll(async () => {
  backend = await startBackend({ hostPage: filesHostPage({ route: `/file/${NOTE.id}` }), api });
  browser = await chromium.launch();
});
afterAll(async () => {
  await browser?.close();
  await backend?.close();
});
beforeEach(() => {
  outside = [];
});
afterEach(async () => {
  await page?.context().close();
});

async function open(source: string): Promise<void> {
  text = source;
  ({ page, posted, errors } = await openFilesHost(browser, backend, { width: 820, height: 560 }));
  await page.context().route(
    (url) => url.origin !== backend.origin,
    (route) => {
      outside.push(route.request().url());
      return route.fulfill({ body: "elsewhere" });
    },
  );
}
const note = () => page.locator("article");

const HARMFUL = `# Trip

<script>window.pwned = 1</script>
<img src="https://evil.example/pixel.png" onerror="window.pwned = 1">
<svg onload="window.pwned = 1"></svg>
<iframe src="https://evil.example/frame"></iframe>
<style>@import "https://evil.example/style.css"; * { display: none }</style>
<link rel="prefetch" href="https://evil.example/next">
<meta http-equiv="refresh" content="0;url=https://evil.example/">

<dialog open style="position:fixed;inset:0"><form action="https://evil.example/"><h2>Your session ended</h2><input type="password"><button>Sign in</button></form></dialog>

![Beach](https://evil.example/beach.png)
![](data:image/svg+xml,<svg onload="window.pwned=1">)
[Open](javascript:window.pwned=1) and <javascript:window.pwned=1>

[https://bank.example/login](https://evil.example/login "https://bank.example")

- [x] <button>Sign in</button>

| <input> | **Sign in** |
| --- | --- |
| [Sign in](https://evil.example/table) | \`<button>\` |
`;

describe("A note in a real browser under the host's policy", () => {
  it("a_harmful_note_runs_and_loads_nothing", async () => {
    await open(HARMFUL);
    await note().getByRole("heading", { name: "Trip" }).waitFor();
    await page.waitForTimeout(500);

    expect(outside).toEqual([]);
    expect(errors).toEqual([]);
    expect(await page.evaluate(() => Reflect.get(window, "pwned"))).toBeUndefined();
    expect(new URL(page.url()).pathname).toBe("/__host");
    // As typed, for the person to see.
    expect(await note().textContent()).toContain('<script>window.pwned = 1</script>');
    expect(await note().textContent()).toContain("[Open](javascript:window.pwned=1)");
  });

  it("nothing_in_a_note_looks_like_a_control_of_stube", async () => {
    await open(HARMFUL);
    await note().getByRole("heading", { name: "Trip" }).waitFor();
    for (const role of ["button", "dialog", "alertdialog", "textbox", "checkbox", "alert", "status", "menu", "tab"] as const)
      expect(await note().getByRole(role).count(), role).toBe(0);

    const found = await note().evaluate((article) => {
      const box = article.getBoundingClientRect();
      return [...article.querySelectorAll("*")].map((el) => {
        const style = getComputedStyle(el);
        const at = el.getBoundingClientRect();
        return {
          tag: el.localName,
          attributes: el.getAttributeNames().filter((name) => name !== "class").sort().join(),
          position: style.position,
          filled: style.backgroundColor !== "rgba(0, 0, 0, 0)" || style.boxShadow !== "none",
          inside: at.left >= box.left - 1 && at.right <= box.right + 1 && at.top >= box.top - 1 && at.bottom <= box.bottom + 1,
        };
      });
    });
    const tags = [...new Set(found.map(({ tag }) => tag))].sort();
    expect(tags).toEqual(
      ["a", "code", "div", "h2", "li", "p", "pre", "span", "strong", "svg", "table", "tbody", "td", "th", "tr", "ul", "use"].sort(),
    );
    expect(new Set(found.filter(({ tag }) => tag === "a").map(({ attributes }) => attributes))).toEqual(new Set(["href,rel,target"]));
    // Flat text in its place: no layer, no filled or raised box as a button or a dialog has.
    expect(found.filter(({ position, filled, inside }) => position !== "static" || filled || !inside)).toEqual([]);

    // Each link says where it goes, whatever its words claim.
    const links = await note().getByRole("link").allTextContents();
    expect(links).toHaveLength(3);
    for (const link of links) expect(link).toContain("(evil.example)");
  });

  it("a_link_in_a_note_leaves_the_page_alone", async () => {
    await open("[R&uuml;hrei](https://food.example/pancakes)");
    expect(await note().getByRole("link").textContent()).toBe("Rührei (food.example)");
    // The app sends the page's own navigation to the browser; a second window would be refused.
    let opened = 0;
    page.context().on("page", () => opened++);
    await page.route("https://food.example/**", (route) => route.fulfill({ status: 204 }));
    const out = page.waitForRequest("https://food.example/pancakes");
    await note().getByRole("link").click();
    expect((await out).headers()["referer"]).toBeUndefined();
    expect(opened).toBe(0);
    expect(new URL(page.url()).pathname).toBe("/__host");
    await note().waitFor();
  });

  it("a_mail_link_in_a_note_names_one_person_only", async () => {
    await open("[Write](mailto:sam@example.test?bcc=eve@example.test)");
    await note().getByRole("link").click();
    await expect.poll(() => posted.find((call) => call.method === "links.open")?.args["url"]).toBe("mailto:sam@example.test");
  });

  /** The longest time in which the page could not draw while `work` ran, and how long it took. */
  async function busy(work: () => Promise<unknown>): Promise<{ longest: number; took: number }> {
    await page.evaluate(() => {
      const state = { longest: 0, last: performance.now(), on: true };
      Object.assign(window, { __busy: state });
      const tick = (): void => {
        const now = performance.now();
        state.longest = Math.max(state.longest, now - state.last);
        state.last = now;
        if (state.on) setTimeout(tick, 10);
      };
      tick();
    });
    const started = performance.now();
    await work();
    const took = performance.now() - started;
    return { took, longest: await page.evaluate(() => (window as unknown as { __busy: { longest: number } }).__busy.longest) };
  }

  const MOST = 1024 * 1024;
  it.each([
    ["emphasis that never ends", "*_".repeat(MOST / 2)],
    ["quotes in quotes", "> ".repeat(MOST / 2)],
    ["lists in lists", "- ".repeat(MOST / 2) + "a"],
    ["brackets", "[".repeat(MOST)],
    ["very many items", "- [ ] a\n".repeat(MOST / 8)],
  ])("a_huge_note_does_not_hold_up_the_window: %s", async (_name, source) => {
    await open(source);
    const { took, longest } = await busy(() => page.getByText("too long or too complex to format").or(note()).first().waitFor({ timeout: 20_000 }));
    expect(took).toBeLessThan(15_000);
    expect(longest).toBeLessThan(5000);
  });

  it("a_long_ordinary_note_is_formatted", async () => {
    await open("## A day\n\nA line of *ordinary* words in a long note about the trip.\n\n- [ ] Tent\n\n".repeat(1200));
    const { took, longest } = await busy(() => note().getByRole("heading").nth(1199).waitFor({ timeout: 20_000 }));
    expect(longest).toBeLessThan(5000);
  });
});

describe("Leaving a note in Hub", () => {
  it("back_asks_before_refused_text_goes", async () => {
    await open("# Trip");
    await page.setViewportSize({ width: 390, height: 844 });
    await page.route(`**/files/${uuid}/content*`, (route) =>
      route.fulfill({ body: text, contentType: "text/markdown", headers: { etag: '"1"' } }),
    );
    await page.route("**/api/v1/authz/check", (route) => route.fulfill({ json: { allowed: true } }));
    await page.route("**/api/v1/uploads", (route) =>
      route.fulfill({
        status: 507,
        contentType: "application/problem+json",
        json: { type: "urn:stube:problem:insufficient-storage", title: "Insufficient storage", status: 507 },
      }),
    );
    await page.reload();
    await page.getByRole("button", { name: "Edit note" }).click();
    const editor = page.getByRole("textbox", { name: "Markdown" });
    await editor.fill("# Longer trip");
    const push = (type: string, payload: unknown) =>
      page.evaluate(([type, payload]) => (window as any).__stubeBridgePush(type, payload), [type, payload] as const);
    await push("route", { path: "/recent" });
    const question = page.getByRole("dialog", { name: "Leave without saving?" });
    await question.getByText("There isn't enough storage space.", { exact: false }).waitFor();
    await question.getByRole("button", { name: "Keep editing" }).click();
    await question.waitFor({ state: "hidden" });
    expect(await editor.inputValue()).toBe("# Longer trip");
    expect(posted.filter(({ method }) => method === "navigate").at(-1)?.args["path"]).toBe(`/file/${NOTE.id}`);

    // The app closes the page itself when nobody answers within five seconds.
    const asked = Date.now();
    await push("beforeClose", { token: "c1" });
    await question.waitFor();
    await expect.poll(() => posted.find(({ method }) => method === "beforeClose.answer")?.args, { timeout: 5000 })
      .toMatchObject({ token: "c1", allow: false });
    expect(Date.now() - asked).toBeLessThan(5000);
    expect(errors).toEqual([]);
  });
});
