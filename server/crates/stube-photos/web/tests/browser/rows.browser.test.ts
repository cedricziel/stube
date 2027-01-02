import { afterEach, describe, expect, it } from "vitest";
import { fireEvent, waitFor } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const mounted: (() => void)[] = [];

afterEach(async () => {
  document.documentElement.style.removeProperty("--text-scale");
  document.documentElement.style.fontSize = "";
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

const KEYS = ["2026-06", "2026-05", "2026-04", "2026-03", "2026-02", "2026-01"];
/** Wide and tall photos mixed, so a month's real height is not the one guessed from its count. */
const items = (key: string) =>
  Array.from({ length: 30 }, (_, n) => ({
    id: `stube:photos:asset:00000000-0000-7000-8000-${key.replace("-", "")}${String(n).padStart(6, "0")}`,
    taken_local: `${key}-${n < 15 ? "20" : "10"}T10:00:00`,
    w: n % 3 === 0 ? 3000 : 800,
    h: 1000,
    kind: "photo",
    favourite: false,
    thumbhash: null,
    thumb_v: "v1",
  }));

/** Photos of the longest day and month there are. */
function september(locale = "de") {
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const module = { id: "photos", version: "0.1.0" };
  const base = createTestContext({ module });
  const ctx = createTestContext({
    module,
    session: { ...base.session, locale },
  });
  const key = "2026-09";
  const photos = items(key).map((item) => ({
    ...item,
    taken_local: `${key}-30T10:00:00`,
  }));
  ctx.api.fetch = (path) =>
    Promise.resolve(
      Response.json(
        /buckets(\?|$)/.test(path)
          ? { buckets: [{ key, count: 30, etag: '"b"' }] }
          : { items: photos },
        { headers: { etag: '"1"' } },
      ),
    );
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  return {
    element,
    title: () => {
      const title = element.querySelector<HTMLElement>(".month-head h2");
      if (!title) throw new Error("no month yet");
      return title;
    },
  };
}

describe("The rows of the timeline", () => {
  it("stays_on_a_month_it_jumped_to_once_its_rows_are_known", async () => {
    await page.viewport(1280, 800);
    const element = document.createElement("div");
    document.body.append(element);
    const ctx = createTestContext({
      module: { id: "photos", version: "0.1.0" },
    });
    ctx.api.fetch = async (path) => {
      const url = new URL(path, location.origin);
      const key = url.pathname.split("/").pop() ?? "";
      const body =
        key === "buckets"
          ? {
              buckets: KEYS.map((each) => ({
                key: each,
                count: 30,
                etag: `"${each}"`,
              })),
            }
          : { items: items(key) };
      // Months answer late and one after another, as over a slow line.
      if (key !== "buckets")
        await new Promise((resolve) =>
          setTimeout(resolve, 150 + (Number(key.slice(5)) % 3) * 100),
        );
      return new Response(JSON.stringify(body), {
        headers: { etag: `"${key}"` },
      });
    };
    const handle = mount(element, ctx);
    element.style.height = "100vh";
    mounted.push(() => void handle.unmount());
    const slider = await waitFor(() => {
      const found = document.querySelector<HTMLInputElement>(
        'input[type="range"]',
      );
      if (!found) throw new Error("no slider yet");
      return found;
    });

    await fireEvent.input(slider, { target: { value: "3" } });
    await fireEvent.change(slider);

    const month = () =>
      document.querySelector<HTMLElement>('[data-month-key="2026-03"]');
    const grid = () => document.querySelector<HTMLElement>('[role="listbox"]');
    const off = () =>
      (month()?.getBoundingClientRect().top ?? 999) -
      (grid()?.getBoundingClientRect().top ?? 0);
    await waitFor(
      () => {
        for (const key of ["2026-04", "2026-03", "2026-02"])
          expect(
            document
              .querySelector(`[data-month-key="${key}"]`)
              ?.getAttribute("data-loaded"),
          ).toBe("true");
      },
      { timeout: 4000 },
    );
    await new Promise((resolve) => setTimeout(resolve, 200));
    // The padding above the first month is the scroller's own.
    expect(Math.abs(off())).toBeLessThanOrEqual(20);
    expect(slider.value).toBe("3");
  });

  it.each([
    [320, 1, 32],
    [320, 1.5, 41],
    [320, 2, 53],
    [1280, 2, 53],
  ])(
    "the_headings_have_room_at_%i_px_with_text_%f",
    async (width, scale, height) => {
      await page.viewport(width, 640);
      document.documentElement.style.setProperty("--text-scale", String(scale));
      const { element } = september();

      await waitFor(() => {
        const day = element.querySelector<HTMLElement>(".day h3");
        const month = element.querySelector<HTMLElement>(".month-head");
        const title = month?.querySelector("h2");
        const photo = element.querySelector(".tile-canvas [role=option]");
        if (!day || !month || !title || !photo) throw new Error("no rows yet");
        const text = document.createRange();
        text.selectNodeContents(day);
        const words = text.getBoundingClientRect();
        expect(day.offsetHeight).toBe(height);
        expect(month.offsetHeight).toBe(height);
        expect(title.offsetHeight).toBeLessThanOrEqual(height);
        // The whole of it, and the year, whatever the font.
        expect(title.scrollWidth).toBeLessThanOrEqual(title.clientWidth);
        expect(title.textContent).toMatch(/^\s*Sept(ember|\.) 2026\s*$/);
        // The month's line, the day's line, then the photos; no text reaches into the next.
        expect(words.top).toBeGreaterThanOrEqual(
          month.getBoundingClientRect().bottom,
        );
        expect(words.bottom).toBeLessThanOrEqual(
          photo.getBoundingClientRect().top,
        );
      });
    },
  );

  it.each([
    ["narrow", "-0.05em", "September 2026", null],
    ["wide", "0.2em", "Sept. 2026", "September 2026"],
  ])(
    "a_month_keeps_one_line_and_its_year_with_%s_letters",
    async (_, spacing, words, said) => {
      await page.viewport(320, 640);
      document.documentElement.style.setProperty("--text-scale", "2");
      const sheet = document.createElement("style");
      sheet.textContent = `* { letter-spacing: ${spacing} !important; }`;
      document.head.append(sheet);
      mounted.push(() => {
        sheet.remove();
      });
      const { title } = september();
      await waitFor(() => {
        expect(title().textContent.trim()).toBe(words);
        expect(title().getAttribute("aria-label")).toBe(said);
        expect(title().scrollWidth).toBeLessThanOrEqual(title().clientWidth);
        expect(title().offsetHeight).toBeLessThanOrEqual(53);
      });
      const { scrollWidth, clientWidth } = document.documentElement;
      expect(scrollWidth).toBe(clientWidth);
    },
  );

  it.each([
    ["en-US", "-0.1em", "Wed, September 30"],
    ["en-US", "0.1em", "Wed, Sep 30"],
    ["en-US", "0.2em", "Wed, Sep 30"],
    ["de", "-0.1em", "Mi., 30. September"],
    ["de", "0.1em", "Mi., 30. Sept."],
  ])(
    "a_day_keeps_its_number_in_%s_with_letters_%s_apart",
    async (locale, spacing, words) => {
      await page.viewport(320, 640);
      document.documentElement.style.setProperty("--text-scale", "2");
      const sheet = document.createElement("style");
      sheet.textContent = `* { letter-spacing: ${spacing} !important; }`;
      document.head.append(sheet);
      mounted.push(() => {
        sheet.remove();
      });
      const { element } = september(locale);
      await waitFor(() => {
        const day = element.querySelector<HTMLElement>(".day h3");
        if (!day) throw new Error("no day yet");
        expect(day.textContent.trim()).toBe(words);
        expect(day.scrollWidth).toBeLessThanOrEqual(day.clientWidth);
      });
      for (
        let box = element.querySelector(".day")?.parentElement;
        box;
        box = box.parentElement
      )
        expect(box.scrollWidth, box.className).toBe(box.clientWidth);
    },
  );

  it.each([1, 1.5, 2])(
    "the_sidebar_shows_its_views_in_full_at_text_times_%s",
    async (scale) => {
      document.documentElement.style.fontSize = `${String(16 * scale)}px`;
      document.documentElement.style.setProperty("--text-scale", String(scale));
      await page.viewport(760, 800);
      const { element } = september();
      const names = await waitFor(() => {
        const found = [
          ...element.querySelectorAll<HTMLElement>(".sidebar .name"),
        ];
        expect(found.map((name) => name.textContent.trim())).toContain(
          "Mediathek",
        );
        return found;
      });
      for (const name of names)
        expect(name.scrollWidth, name.textContent).toBeLessThanOrEqual(
          name.clientWidth,
        );
    },
  );
});
