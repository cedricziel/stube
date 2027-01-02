import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const ALBUM = "stube:photos:album:00000000-0000-7000-8000-000000000001";
const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json" },
  });
const mounted: (() => void)[] = [];

afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

/** The album page, whose first page of photos waits for `arrive`. */
async function open(width: number, news: number): Promise<() => void> {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: `/albums/${ALBUM}`,
    session: {
      kind: "user",
      accountId: "0190aa00-0000-7000-8000-0000000000a1",
      householdId: "0190aa00-0000-7000-8000-0000000000c1",
      role: "owner",
      locale: "en-US",
    },
  });
  let arrive = (): void => undefined;
  const held = new Promise<void>((done) => {
    arrive = done;
  });
  ctx.api.fetch = async (target) => {
    const url = new URL(target, location.origin);
    if (url.pathname.endsWith("/assets")) {
      await held;
      return json({
        items: [],
        next_cursor: "more",
        totals: {
          photos: 4213,
          videos: 87,
          first_taken: "2025-12-30 9:00:00.0",
          last_taken: "2026-07-12 10:00:00.0",
          new: news,
          never_opened: false,
        },
      });
    }
    if (url.pathname.startsWith("/api/photos/v1/albums/"))
      return json({
        id: ALBUM,
        title: "Summer holiday",
        description: "",
        sort: "taken_desc",
        revision: 1,
        role: "owner",
        updated_at: "2026-07-12T10:00:00Z",
      });
    return json({ items: [], next_cursor: null });
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  return arrive;
}

const find = async (selector: string): Promise<HTMLElement> =>
  waitFor(() => {
    const node = document.querySelector<HTMLElement>(selector);
    if (!node) throw new Error(`no ${selector}`);
    return node;
  });

/** Whether `part` of the element's text stands on one line. */
function unbroken(node: HTMLElement, part: RegExp): boolean {
  const text = node.firstChild;
  const found = part.exec(text?.textContent ?? "");
  if (!text || !found) throw new Error(`no ${String(part)}`);
  const range = document.createRange();
  range.setStart(text, found.index);
  range.setEnd(text, found.index + found[0].length);
  return (
    new Set([...range.getClientRects()].map((box) => Math.round(box.top)))
      .size === 1
  );
}

describe("The album's header on a phone", () => {
  it.each([
    [320, 3, "3"],
    [390, 3, "3"],
    [320, 100, "99\\+"],
    [390, 100, "99\\+"],
  ])(
    "keeps_the_title_still_and_each_count_whole_at_%i_with_%i_new",
    async (width, news, said) => {
      const arrive = await open(width, news);
      const title = await find("[data-album-heading]");
      // The buttons above the cover are fetched first; they are not what is measured.
      await new Promise((done) => setTimeout(done, 500));
      const before = Math.round(title.getBoundingClientRect().top);

      arrive();
      const line = await find("[data-album-contents]");
      await waitFor(() => {
        expect(line.textContent).toContain("videos");
      });

      // It does take two lines here, or this proves nothing.
      expect(line.getBoundingClientRect().height).toBeGreaterThan(
        1.5 * Number.parseFloat(getComputedStyle(line).lineHeight),
      );
      expect(Math.round(title.getBoundingClientRect().top)).toBe(before);
      // At its own width and at every narrower one a longer language could leave it.
      for (let room = line.clientWidth; room >= 200; room -= 3) {
        line.style.width = `${String(room)}px`;
        expect(
          unbroken(line, /4,213\sphotos/),
          `photos at ${String(room)}`,
        ).toBe(true);
        expect(unbroken(line, /87\svideos/), `videos at ${String(room)}`).toBe(
          true,
        );
        expect(
          unbroken(line, new RegExp(`${said}\\snew`)),
          `new at ${String(room)}`,
        ).toBe(true);
        for (const date of [/December\s30,\s2025/, /July\s12,\s2026/])
          expect(unbroken(line, date), `dates at ${String(room)}`).toBe(true);
      }
    },
  );
});
