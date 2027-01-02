import { mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import "@stube/tokens/fonts.css";
import "@stube/tokens/tokens.css";
import { largeText } from "../../../packages/ui/test/large-text.ts";
import GuestPage from "../../src/GuestPage.svelte";

/** A module with a list of `height` px that scrolls on its own, as Files has. */
const entry = (height: number) =>
  `data:text/javascript,${encodeURIComponent(`
export function mount(el, ctx) {
  ctx.window.setTitle("Sommer am Meer", true);
  el.style.blockSize = "100%";
  const list = document.createElement("div");
  list.id = "list";
  list.style.cssText = "block-size: 100%; overflow-y: auto";
  const rows = document.createElement("div");
  rows.style.blockSize = "${String(height)}px";
  list.append(rows);
  el.append(list);
  return { unmount() {} };
}`)}//`;

let view: Record<string, unknown> | undefined;

beforeEach(() => {
  vi.spyOn(navigator, "language", "get").mockReturnValue("de");
});

afterEach(async () => {
  if (view) await unmount(view);
  view = undefined;
  document.body.replaceChildren();
  document.body.style.margin = "";
  document.documentElement.lang = "en";
  document.documentElement.style.removeProperty("--text-scale");
  document.documentElement.style.fontSize = "";
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  await page.viewport(1280, 800);
});

async function open(scale: number, height: number) {
  await page.viewport(320, 640);
  document.body.style.margin = "0";
  document.documentElement.style.fontSize = `${String(16 * scale)}px`;
  largeText(scale);
  vi.stubGlobal("fetch", (path: string) =>
    Promise.resolve(
      path.endsWith("/redeem")
        ? Response.json({
            access_token: "bearer",
            token_type: "Bearer",
            expires_in: 600,
            object: "stube:files:folder:0190aa00-0000-7000-8000-000000000001",
            role: "viewer",
          })
        : Response.json({
            build: "1",
            bundle: {
              entry: entry(height),
              css: [],
              contract: "^1",
              runtime: "bundled",
              windows: { multi: false },
              backgrounds: [],
              accepts: [],
            },
          }),
    ),
  );
  const target = document.createElement("div");
  document.body.append(target);
  view = mount(GuestPage, { target, props: { initial: "secret" } });
  const list = await vi.waitFor(() => {
    const found = target
      .querySelector("main .host")
      ?.shadowRoot?.querySelector<HTMLElement>("#list");
    if (!found) throw new Error("no list");
    return found;
  });
  // Mounted: the page no longer says that it opens.
  await vi.waitFor(() => {
    expect(target.querySelector("main > [role=status]")).toBeNull();
  });
  const header = target.querySelector("header");
  if (!header) throw new Error("no header");
  return { list, header };
}

/** Lets a scroll be told and drawn. */
const settled = async () => {
  for (let n = 0; n < 4; n++)
    await new Promise((done) => requestAnimationFrame(done));
};
const SENTENCE = "Jemand hat das mit dir geteilt.";

it("the_sentence_scrolls_away_with_the_list_when_it_is_tall", async () => {
  const { list, header } = await open(2, 3000);
  await vi.waitFor(() => {
    expect(header.textContent).toContain(SENTENCE);
  });
  const before = header.getBoundingClientRect().height;
  expect(before).toBeGreaterThan(640 / 4);

  list.scrollTop = 600;
  expect(list.scrollTop).toBe(600);
  const row = () =>
    list.firstElementChild?.getBoundingClientRect().top ?? Infinity;
  const at = row();
  await settled();
  expect(header.textContent).not.toContain(SENTENCE);
  expect(header.textContent).toContain("Sommer am Meer");
  expect(header.getBoundingClientRect().height).toBeLessThan(before);
  // What is being read stays where it is.
  expect(Math.abs(row() - at)).toBeLessThanOrEqual(1);

  list.scrollTop = 0;
  await settled();
  expect(header.textContent).toContain(SENTENCE);
});

it.each([
  ["long", 3000],
  ["short", 100],
])("the_sentence_is_back_when_a_%s_list_takes_the_place", async (_, height) => {
  const { list, header } = await open(2, 3000);
  list.scrollTop = 600;
  await settled();
  expect(header.textContent).not.toContain(SENTENCE);

  const next = list.cloneNode(true) as HTMLElement;
  const rows = next.firstElementChild as HTMLElement;
  rows.style.blockSize = `${String(height)}px`;
  list.replaceWith(next);
  await settled();
  expect(next.scrollTop).toBe(0);
  expect(header.textContent).toContain(SENTENCE);
  if (height < 1000) return;

  next.scrollTop = 600;
  const at = rows.getBoundingClientRect().top;
  await settled();
  expect(header.textContent).not.toContain(SENTENCE);
  expect(Math.abs(rows.getBoundingClientRect().top - at)).toBeLessThanOrEqual(
    1,
  );
  next.scrollTop = 0;
  await settled();
  expect(header.textContent).toContain(SENTENCE);
});

it("the_sentence_is_back_when_the_list_gets_too_short_to_scroll", async () => {
  const { list, header } = await open(2, 3000);
  list.scrollTop = 600;
  await settled();
  expect(header.textContent).not.toContain(SENTENCE);
  (list.firstElementChild as HTMLElement).style.blockSize = "100px";
  await settled();
  expect(header.textContent).toContain(SENTENCE);
});

it("the_end_of_a_short_list_can_be_reached", async () => {
  const { list, header } = await open(2, 400);
  // For every length between one that fits and one well past the sentence.
  for (let height = 400; height <= 800; height += 20) {
    const rows = list.firstElementChild as HTMLElement;
    rows.style.blockSize = `${String(height)}px`;
    list.scrollTop = 0;
    await settled();
    list.scrollTop = height;
    await settled();
    expect(
      rows.getBoundingClientRect().bottom - list.getBoundingClientRect().bottom,
      `${String(height)} px, ${header.textContent}`,
    ).toBeLessThanOrEqual(1);
  }
});

it("the_sentence_stays_at_normal_size", async () => {
  const { list, header } = await open(1, 3000);
  list.scrollTop = 600;
  expect(list.scrollTop).toBe(600);
  await settled();
  expect(header.textContent).toContain(SENTENCE);
});
