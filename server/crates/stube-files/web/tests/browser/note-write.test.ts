import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { axeViolations } from "../../test/axe.ts";
import { syntaxTreeAvailable } from "@codemirror/language";
import { RangeValue } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { MarkdownParser } from "@lezer/markdown";
import { page, userEvent } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/fonts.css";
import { markdown } from "../../src/write/grammar.ts";
import { fileId, folderId, problem } from "../../test/fixtures.ts";
import {
  BOOK,
  notePath,
  notesServer,
  openNotes,
} from "../../test/notes-server.ts";

const TRIPS = folderId(2);
const NOTE = fileId(10);
const TEXT = `# Weekend at the lake

We leave on **Friday at four** and take the *slow* road. The key is with [the house keeper](https://example.org/house), and the way is in [[Lake house]].

## To pack

- [x] Rain jackets
- [ ] Charger for the boat
- [ ] Board games
  - the one with trains
  - a pack of cards

## First evening

1. Light the stove
2. Cook the \`one pot\` pasta
3. Walk to the pier

\`\`\`
Wi-Fi: guest
Door:  left of the shed
\`\`\`

Pancakes on Sunday, ~~Saturday~~. #trips
`;

const PLAN = `# Weekend at the lake

> The key is with the neighbour.
> Ring twice.

![The way from the station](way.png)

| What | Who | Cost |
| --- | --- | --: |
| Bread and **cheese** | Kim | 12 |
| Coffee | Sam | 7 |
| Firewood, two bags | | 18 |
`;

/** A drawn map, so that no picture of a real place is needed. */
function drawn(): Promise<Blob> {
  const canvas = new OffscreenCanvas(560, 180);
  const paint = canvas.getContext("2d");
  if (!paint) throw new Error("no canvas");
  const fill = (
    colour: string,
    ...box: [number, number, number, number]
  ): void => {
    paint.fillStyle = colour;
    paint.fillRect(...box);
  };
  fill("#cfe3cf", 0, 0, 560, 180);
  fill("#9cc4dd", 330, 0, 230, 180);
  fill("#f4efe4", 0, 80, 330, 18);
  fill("#8a5a3c", 292, 52, 30, 28);
  fill("#5b5b66", 24, 58, 44, 22);
  return canvas.convertToBlob();
}

const cleanup: (() => unknown)[] = [];
// The page fetches these when first opened. On a busy machine that took most of the first test's time.
beforeAll(async () => {
  await Promise.all([
    import("../../src/notes/Notes.svelte"),
    import("../../src/write/Writer.svelte"),
  ]);
}, 60_000);
afterEach(async () => {
  vi.restoreAllMocks();
  for (const off of cleanup.splice(0)) await off();
  delete document.documentElement.dataset["theme"];
  document.body.replaceChildren();
});

async function open(
  width = 980,
  height = 760,
  text = TEXT,
  canEdit = true,
  pictured = false,
  route = notePath(NOTE),
) {
  await page.viewport(width, height);
  const server = notesServer();
  server.books.push({
    id: BOOK,
    name: "Notes",
    own: true,
    shared: false,
    can_edit: canEdit,
  });
  server.folders.set(TRIPS, { name: "Trips", parent: BOOK });
  const add = (n: number, name: string, parent: string, text: string): void => {
    server.files.set(fileId(n), { name, parent, text, version: 1 });
  };
  add(10, "Weekend.md", TRIPS, text);
  add(11, "Lake house.md", TRIPS, "Key is with the neighbour.");
  add(12, "Garden.md", BOOK, "Beans in May");
  if (pictured) {
    server.files.set(fileId(13), {
      name: "way.png",
      parent: TRIPS,
      text: "",
      version: 1,
    });
    const src = URL.createObjectURL(await drawn());
    server.api = { ...server.api, mediaUrl: () => src };
    cleanup.push(() => {
      URL.revokeObjectURL(src);
    });
  }
  document.body.style.margin = "0";
  const app = openNotes(
    server,
    route,
    route.startsWith("/file/") ? "files" : "notes",
  );
  app.el.style.blockSize = "100vh";
  app.el.style.background = "var(--surface)";
  app.el.style.color = "var(--ink)";
  cleanup.push(() => app.unmount());
  const note = page.getByRole("textbox", { name: "Text of Weekend" });
  await expect.element(note).toBeVisible();
  const el = note.element() as HTMLElement;
  // The editor stops reading after 20 ms and goes on later. Until then the rest shows its signs.
  await vi.waitFor(() => {
    const view = EditorView.findFromDOM(el);
    expect(view && syntaxTreeAvailable(view.state, view.viewport.to)).toBe(
      true,
    );
  });
  return {
    ...app,
    server,
    note,
    el,
    saved: () => server.files.get(NOTE)?.text,
  };
}

/** Keeps a picture for a review: `VITE_CAPTURE=../../.shots pnpm exec vitest run <this file>`. */
const shot = async (name: string): Promise<void> => {
  const out: unknown = import.meta.env["VITE_CAPTURE"];
  if (typeof out === "string")
    await page.screenshot({ path: `${out}/write-${name}.png` });
};

/** What scrolls the note. */
function bodyOf(el: HTMLElement): Element {
  const body = el.closest(".body");
  if (!body) throw new Error("no page");
  return body;
}

/** The place of `words` on the page. */
function placeOf(el: HTMLElement, words: string): DOMRect {
  const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
  for (let node = walk.nextNode(); node; node = walk.nextNode()) {
    const at = node.nodeValue?.indexOf(words) ?? -1;
    if (at < 0) continue;
    const range = document.createRange();
    range.setStart(node, at);
    range.setEnd(node, at + words.length);
    return range.getBoundingClientRect();
  }
  throw new Error(`"${words}" is not on the page`);
}

/** Presses the mouse in the middle of `words`. */
async function press(
  el: HTMLElement,
  words: string,
  modifiers: "Control"[] = [],
): Promise<void> {
  const spot = placeOf(el, words);
  const box = el.getBoundingClientRect();
  await userEvent.click(el, {
    position: {
      x: spot.x + spot.width / 2 - box.x,
      y: spot.y + spot.height / 2 - box.y,
    },
    modifiers,
  });
}

/**
 * Taps after `words` as a phone does. The system puts the caret there between the presses of the
 * mouse that follow a touch, and tells the page about it only after the release.
 */
function tap(el: HTMLElement, words: string): void {
  touch(el, words)();
}

/** The first half of a tap. What it returns puts the caret and ends the tap. */
function touch(el: HTMLElement, words: string): () => void {
  const spot = placeOf(el, words);
  const at = { clientX: spot.right, clientY: spot.y + spot.height / 2 };
  const under = document.elementFromPoint(at.clientX - 1, at.clientY) ?? el;
  const told = { ...at, bubbles: true, cancelable: true, composed: true };
  under.dispatchEvent(
    new PointerEvent("pointerdown", { ...told, pointerType: "touch" }),
  );
  under.dispatchEvent(new TouchEvent("touchstart", told));
  under.dispatchEvent(
    new PointerEvent("pointerup", { ...told, pointerType: "touch" }),
  );
  under.dispatchEvent(new TouchEvent("touchend", told));
  under.dispatchEvent(new MouseEvent("mousedown", told));
  el.focus({ preventScroll: true });
  return () => {
    const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    for (let node = walk.nextNode(); node; node = walk.nextNode()) {
      const found = node.nodeValue?.indexOf(words) ?? -1;
      if (found >= 0)
        document.getSelection()?.collapse(node, found + words.length);
    }
    under.dispatchEvent(new MouseEvent("mouseup", told));
    under.dispatchEvent(new MouseEvent("click", told));
  };
}

/** A touch screen. Safari lays its keyboard over the page: only the visual viewport gets smaller. */
function phone(width: number, height: number) {
  const seen = Object.assign(new EventTarget(), {
    width,
    height,
    offsetTop: 0,
    offsetLeft: 0,
    scale: 1,
  });
  const real = window.visualViewport;
  const matches = window.matchMedia.bind(window);
  Object.defineProperty(window, "visualViewport", {
    value: seen,
    configurable: true,
  });
  window.matchMedia = (query) =>
    query === "(pointer: coarse)"
      ? Object.assign(new EventTarget(), matches("all"), { matches: true })
      : matches(query);
  cleanup.push(() => {
    Object.defineProperty(window, "visualViewport", {
      value: real,
      configurable: true,
    });
    window.matchMedia = matches;
  });
  return seen;
}

describe("Writing in a note", () => {
  for (const [name, width, height] of [
    ["desktop", 980, 760],
    ["phone", 390, 844],
  ] as const)
    for (const theme of ["light", "dark"] as const)
      it(`a_note_is_a_page: ${name} ${theme}`, async () => {
        document.documentElement.dataset["theme"] = theme;
        const { el } = await open(width, height);
        // A slow computer finishes the end of the note a moment later.
        for (const sign of ["**", "[ ]", "](", "[[", "```", "~~", "## "])
          await expect.poll(() => el.innerText).not.toContain(sign);
        await shot(`${name}-${theme}`);
        await press(el, "Friday at");
        expect(el.innerText).toContain("**Friday at four**");
        expect(el.innerText).not.toContain("*slow*");
        await shot(`${name}-${theme}-bold`);
        expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
      });

  it("signs_show_only_where_the_cursor_is", async () => {
    const { el } = await open();
    await press(el, "slow");
    expect(el.innerText).toContain("*slow*");
    await press(el, "one pot");
    expect(el.innerText).toContain("`one pot`");
    expect(el.innerText).not.toContain("*slow*");
    await press(el, "To pack");
    expect(el.innerText).toContain("## To pack");
    await press(el, "Light the");
    expect(el.innerText).not.toContain("## To pack");
  });

  it("a_press_puts_the_cursor_where_it_was_made", async () => {
    // The signs appear on release, and must not turn the press into a selection.
    const { el, saved, ui } = await open();
    await press(el, "Friday at four");
    await userEvent.keyboard("X");
    expect(el.innerText).toMatch(
      /\*\*Fri\S*X\S* ?a?X?t? four\*\*|\*\*Friday X?a?X?t?X? ?four\*\*/,
    );
    ui.getByRole("treeitem", { name: "Garden" }).click();
    await expect.poll(() => saved()?.replace("X", "")).toBe(TEXT);
  });

  for (const words of [
    "Friday at",
    "Light the",
    "one pot",
    "To pack",
    "Weekend",
  ])
    it(`a_first_tap_puts_the_cursor_where_it_was_made: ${words}`, async () => {
      const { el, saved, ui } = await open(390, 844);
      tap(el, words);
      await new Promise((resolve) => setTimeout(resolve, 50));
      await userEvent.keyboard("X");
      ui.getByRole("button", { name: "Back to the notes" }).click();
      await expect.poll(() => saved()).toBe(TEXT.replace(words, `${words}X`));
    });

  it("a_second_tap_right_after_the_first_counts", async () => {
    const { el, saved, ui } = await open(390, 844);
    const pause = (ms: number) =>
      new Promise((resolve) => setTimeout(resolve, ms));
    const late = (event: Event): void => {
      event.stopImmediatePropagation();
    };
    window.addEventListener("selectionchange", late, { capture: true });
    cleanup.push(() => {
      window.removeEventListener("selectionchange", late, { capture: true });
    });
    const tell = (): void => {
      window.removeEventListener("selectionchange", late, { capture: true });
      document.dispatchEvent(new Event("selectionchange"));
    };
    tap(el, "Friday at");
    await pause(50);
    const before = el.innerText;
    const end = touch(el, "Light the");
    // The phone tells about the first tap while the finger is down again. Nothing moves under it.
    tell();
    await pause(50);
    expect(el.innerText).toBe(before);
    end();
    await pause(50);
    await userEvent.keyboard("X");
    ui.getByRole("button", { name: "Back to the notes" }).click();
    await expect
      .poll(() => saved())
      .toBe(TEXT.replace("Light the", "Light theX"));
  });

  for (const app of [false, true])
    it(`the_line_one_writes_in_stays_above_the_keyboard: ${app ? "app" : "Safari"}`, async () => {
      const seen = phone(390, 844);
      const { el, ui } = await open(390, 844);
      tap(el, "#trips");
      await new Promise((resolve) => setTimeout(resolve, 50));
      seen.height = 500;
      seen.dispatchEvent(new Event("resize"));
      // The web view of an app is laid out smaller only after it told so, without another event.
      if (app) {
        await new Promise((resolve) => setTimeout(resolve, 50));
        await page.viewport(390, 500);
      }
      const bar = ui.getByRole("toolbar");
      const line = (): DOMRect | undefined =>
        document
          .getSelection()
          ?.focusNode?.parentElement?.closest(".cm-line")
          ?.getBoundingClientRect();
      for (let n = 1; n <= 15; n++) {
        await userEvent.keyboard(`{Enter}Line ${String(n)}`);
        // At the end of the note, its edge is below the bar.
        await expect
          .poll(() => Math.abs(bar.getBoundingClientRect().bottom - 490))
          .toBeLessThan(12);
        await expect
          .poll(() => line()?.bottom)
          .toBeLessThanOrEqual(bar.getBoundingClientRect().top);
        expect(line()?.top).toBeGreaterThan(50);
      }
      if (!app) {
        // Sideways, the keyboard leaves no room at all. Upright again, the line is back.
        for (const height of [-32, 500]) {
          seen.height = height;
          seen.dispatchEvent(new Event("resize"));
          await new Promise((resolve) => setTimeout(resolve, 50));
        }
        await expect
          .poll(() => Math.abs(bar.getBoundingClientRect().bottom - 490))
          .toBeLessThan(12);
        await expect
          .poll(() => line()?.bottom)
          .toBeLessThanOrEqual(bar.getBoundingClientRect().top);
        expect(line()?.top).toBeGreaterThan(50);
      }
      // Without the keyboard, the note has its room again.
      if (app) await page.viewport(390, 844);
      seen.height = 844;
      seen.dispatchEvent(new Event("resize"));
      await expect
        .poll(() => bar.getBoundingClientRect().bottom)
        .toBeGreaterThan(800);
    });

  it("the_bar_fits_a_small_phone", async () => {
    phone(320, 568);
    const { el, ui } = await open(320, 568);
    tap(el, "Friday at");
    const bar = await ui.findByRole("toolbar", { name: "Format" });
    const buttons = await vi.waitFor(() => {
      const all = [...bar.querySelectorAll("button")];
      expect(all).toHaveLength(7);
      return all.map((button) => button.getBoundingClientRect());
    });
    expect(Math.min(...buttons.map((box) => box.left))).toBeGreaterThanOrEqual(
      0,
    );
    expect(Math.max(...buttons.map((box) => box.right))).toBeLessThanOrEqual(
      320,
    );
    for (const box of buttons) expect(box.width).toBeGreaterThanOrEqual(44);
    const page = el.closest(".body");
    expect(page?.scrollWidth).toBe(page?.clientWidth);
    await shot("small-phone-bar");
  });

  for (const where of ["Notes", "Files"] as const)
    it(`the_line_one_writes_in_shows_on_a_phone_held_sideways: ${where}`, async () => {
      const seen = phone(844, 390);
      const { el, ui, server } = await open(
        844,
        390,
        TEXT,
        true,
        false,
        where === "Files" ? `/file/${NOTE}` : undefined,
      );
      const above = (): Element | null =>
        ui.queryByRole("button", {
          name: where === "Files" ? "Download" : "More",
        });
      expect(above()).toBeTruthy();
      tap(el, "#trips");
      await new Promise((resolve) => setTimeout(resolve, 50));
      seen.height = 140;
      seen.dispatchEvent(new Event("resize"));
      const line = (): DOMRect | undefined =>
        document
          .getSelection()
          ?.focusNode?.parentElement?.closest(".cm-line")
          ?.getBoundingClientRect();
      for (let n = 1; n <= 6; n++) {
        await userEvent.keyboard(`{Enter}Line ${String(n)}`);
        await expect.poll(() => line()?.bottom).toBeLessThanOrEqual(140);
        expect(line()?.top).toBeGreaterThanOrEqual(0);
      }
      await shot(`sideways-${where}`);
      // Safari on an iPhone leaves no more than this.
      seen.height = 50;
      seen.dispatchEvent(new Event("resize"));
      for (const words of ["{Enter}Line 7", "{Enter}Line 8"]) {
        await userEvent.keyboard(words);
        await expect.poll(() => line()?.bottom).toBeLessThanOrEqual(50);
        expect(line()?.top).toBeGreaterThanOrEqual(0);
      }
      seen.height = 140;
      seen.dispatchEvent(new Event("resize"));
      expect(above()).toBeNull();
      expect(ui.queryByRole("toolbar", { name: "Format" })).toBeNull();

      // What was not saved is said all the same: without an answer, and with a refusal.
      server.fail = (method) => {
        if (method === "GET") return undefined;
        throw new TypeError("no connection");
      };
      await userEvent.keyboard("!{Control>}s{/Control}");
      await expect
        .poll(() =>
          ui.queryByText("Not saved: no connection", { ignore: "header *" }),
        )
        .toBeTruthy();
      expect(
        ui
          .getByText("Not saved: no connection", { ignore: "header *" })
          .getBoundingClientRect().height,
      ).toBeGreaterThan(0);
      await expect.poll(() => line()?.bottom).toBeLessThanOrEqual(140);
      server.fail = (method) =>
        method === "GET"
          ? undefined
          : problem(
              507,
              "urn:stube:problem:insufficient-storage",
              "Insufficient storage",
            );
      await userEvent.keyboard("!{Control>}s{/Control}");
      await expect
        .poll(() => ui.queryByRole("alert")?.textContent)
        .toContain("storage space");
      await expect.poll(() => line()?.bottom).toBeLessThanOrEqual(140);
      server.fail = undefined;
      await userEvent.keyboard("{Control>}s{/Control}");
      await expect.poll(() => ui.queryByRole("alert")).toBeNull();
      await expect
        .poll(() => server.files.get(NOTE)?.text)
        .toContain("Line 8!!");

      seen.height = 390;
      seen.dispatchEvent(new Event("resize"));
      await expect.poll(above).toBeTruthy();
      expect(ui.queryByRole("toolbar", { name: "Format" })).toBeTruthy();
    });

  it("the_menu_opens_above_the_line_when_the_keyboard_is_below_it", async () => {
    const seen = phone(390, 844);
    const { el } = await open(390, 844);
    tap(el, "Walk to the pier");
    await new Promise((resolve) => setTimeout(resolve, 50));
    seen.height = 500;
    seen.dispatchEvent(new Event("resize"));
    await userEvent.keyboard("{Enter}/");
    const menu = page.getByRole("listbox", { name: "What to insert" });
    await expect.element(menu).toBeVisible();
    expect(placeOf(el, "/").bottom).toBeGreaterThan(300);
    await expect
      .poll(
        () =>
          (menu.element().parentElement?.getBoundingClientRect().bottom ??
            NaN) - placeOf(el, "/").top,
      )
      .toBeLessThanOrEqual(1);
  });

  for (const words of ["Weekend at the lake", "Walk to the pier"])
    it(`the_menu_fits_between_the_header_and_the_bar: ${words}`, async () => {
      const seen = phone(390, 660);
      const { el, ui } = await open(390, 660);
      tap(el, words);
      await new Promise((resolve) => setTimeout(resolve, 50));
      seen.height = 330;
      seen.dispatchEvent(new Event("resize"));
      await userEvent.keyboard("{Enter}/");
      const menu = page.getByRole("listbox", { name: "What to insert" });
      await expect.element(menu).toBeVisible();
      const layer = menu.element().closest<HTMLElement>(".layer");
      if (!layer) throw new Error("no list");
      const inView = (box: DOMRect): void => {
        expect(box.top).toBeGreaterThanOrEqual(
          bodyOf(el).getBoundingClientRect().top,
        );
        expect(box.bottom).toBeLessThanOrEqual(
          ui.getByRole("toolbar", { name: "Format" }).getBoundingClientRect()
            .top,
        );
      };
      const options = menu.getByRole("option").elements();
      expect(options.length).toBeGreaterThan(5);
      await vi.waitFor(() => {
        inView(layer.getBoundingClientRect());
      });
      inView((options[0] as Element).getBoundingClientRect());
      await shot(`menu-phone-${words.slice(0, 4)}`);
      // A finger scrolls the list, and it stays there.
      layer.scrollTop = 1000;
      await new Promise((resolve) => setTimeout(resolve, 100));
      inView((options.at(-1) as Element).getBoundingClientRect());
      expect(options[0]?.getAttribute("aria-selected")).toBe("true");
      layer.scrollTop = 0;
      // The last entry is reached with the keys, and the list follows.
      await userEvent.keyboard("{ArrowUp}");
      await expect
        .poll(() => options.at(-1)?.getAttribute("aria-selected"))
        .toBe("true");
      const last = (options.at(-1) as Element).getBoundingClientRect();
      expect(last.bottom).toBeLessThanOrEqual(
        layer.getBoundingClientRect().bottom,
      );
      inView(last);
    });

  // Safari's page zoom, for larger text, raises the scale as two fingers do.
  it.each([
    ["upright", 268, 476, 256],
    ["sideways", 500, 225, 31],
  ])(
    "the_line_one_writes_in_shows_at_150_percent: %s",
    async (_, width, height, left) => {
      const seen = Object.assign(phone(width, height), { scale: 1.5 });
      const { el } = await open(width, height);
      const keyboard = (room: number): void => {
        seen.height = room;
        seen.dispatchEvent(new Event("resize"));
      };
      const line = (): DOMRect | undefined =>
        document
          .getSelection()
          ?.focusNode?.parentElement?.closest(".cm-line")
          ?.getBoundingClientRect();
      tap(el, "#trips");
      await new Promise((resolve) => setTimeout(resolve, 50));
      keyboard(left);
      for (let n = 1; n <= 4; n++) {
        await userEvent.keyboard(`{Enter}Line ${String(n)}`);
        await expect.poll(() => line()?.bottom).toBeLessThanOrEqual(left);
        expect(line()?.top).toBeGreaterThanOrEqual(0);
      }
      // Two fingers on top of that show a part of the page, and nothing follows them.
      const before = line()?.top;
      Object.assign(seen, { scale: 3, width: width / 2 });
      keyboard(left / 2);
      await new Promise((resolve) => setTimeout(resolve, 50));
      expect(line()?.top).toBe(before);
    },
  );

  it("a_line_tapped_low_is_above_the_keyboard_before_a_letter_is_typed", async () => {
    const seen = phone(390, 635);
    const lines = Array.from(
      { length: 40 },
      (_, n) => `Line ${String(n + 1)} of many`,
    );
    const { el } = await open(390, 635, lines.join("\n\n"));
    // Safari moves the page up by this much, so that less of it is left than the keyboard leaves.
    document.body.style.paddingBottom = "400px";
    cleanup.push(() => {
      document.body.style.paddingBottom = "";
      window.scrollTo(0, 0);
    });
    const low = [...lines].reverse().find((words) => {
      try {
        return placeOf(el, words).bottom < 600;
      } catch {
        return false;
      }
    });
    if (low === undefined) throw new Error("no line");
    expect(placeOf(el, low).bottom).toBeGreaterThan(450);
    tap(el, low);
    await new Promise((resolve) => setTimeout(resolve, 50));
    seen.height = 384;
    window.scrollTo(0, 330);
    seen.offsetTop = window.scrollY;
    seen.dispatchEvent(new Event("resize"));
    window.addEventListener("scroll", () => (seen.offsetTop = window.scrollY), {
      once: true,
    });
    await new Promise((resolve) => setTimeout(resolve, 200));
    seen.dispatchEvent(new Event("scroll"));
    await expect.poll(() => placeOf(el, low).bottom).toBeLessThanOrEqual(384);
    expect(placeOf(el, low).top).toBeGreaterThanOrEqual(0);
    expect(window.scrollY).toBe(0);
  });

  it("without_room_for_a_menu_enter_is_a_new_line", async () => {
    const seen = phone(844, 390);
    const { el, saved } = await open(844, 390, "Start");
    tap(el, "Start");
    await new Promise((resolve) => setTimeout(resolve, 50));
    seen.height = 50;
    seen.dispatchEvent(new Event("resize"));
    await userEvent.keyboard("{Enter}/");
    await new Promise((resolve) => setTimeout(resolve, 100));
    expect(page.getByRole("listbox").elements()).toEqual([]);
    await userEvent.keyboard("{Enter}End{Control>}s{/Control}");
    await expect.poll(saved).toBe("Start\n/\nEnd");
  });

  it("without_room_for_a_menu_no_picture_is_called_missing", async () => {
    const seen = phone(844, 390);
    const { el, saved } = await open(844, 390, "Start", true, true);
    tap(el, "Start");
    await new Promise((resolve) => setTimeout(resolve, 50));
    seen.height = 50;
    seen.dispatchEvent(new Event("resize"));
    await userEvent.keyboard("{Enter}![[[[way");
    await new Promise((resolve) => setTimeout(resolve, 100));
    expect(el.innerText).toContain("![[way");
    expect(page.getByRole("listbox").elements()).toEqual([]);
    expect(el.closest(".writer")?.textContent).not.toContain("No picture");
    await userEvent.keyboard("{Enter}End{Control>}s{/Control}");
    await expect.poll(saved).toBe("Start\n![[way\nEnd");
  });

  it("looking_around_saves_nothing", async () => {
    const { el, server, saved, ui } = await open();
    await press(el, "slow");
    await userEvent.keyboard(
      "{ArrowDown}{ArrowDown}{Home}{End}{Control>}a{/Control}{ArrowLeft}",
    );
    ui.getByRole("treeitem", { name: "Garden" }).click();
    await expect
      .element(page.getByRole("textbox", { name: "Text of Garden" }))
      .toBeVisible();
    expect(saved()).toBe(TEXT);
    expect(
      server.log.filter((line) => /^PUT|^POST .*(?:files|uploads)/.test(line)),
    ).toEqual([]);
  });

  it("a_box_is_ticked_with_the_mouse_and_the_keyboard", async () => {
    const { ui, saved } = await open();
    const box = page.getByRole("checkbox", { name: "Charger for the boat" });
    await userEvent.click(box);
    await expect.element(box).toBeChecked();
    const games = ui.getByRole("checkbox", { name: "Board games" });
    games.focus();
    await userEvent.keyboard(" ");
    await expect
      .poll(saved, { timeout: 4000 })
      .toBe(
        TEXT.replace("[ ] Charger", "[x] Charger").replace(
          "[ ] Board",
          "[x] Board",
        ),
      );
  });

  it("enter_goes_on_with_a_list_and_ends_it", async () => {
    const { el } = await open(980, 760, "- [x] Milk");
    await press(el, "Milk");
    await userEvent.keyboard("{End}{Enter}Bread");
    await expect
      .element(page.getByRole("checkbox", { name: "Bread" }))
      .not.toBeChecked();
    await userEvent.keyboard("{Enter}{Enter}Later");
    expect(page.getByRole("checkbox").elements()).toHaveLength(2);
    await userEvent.keyboard("{Control>}zzzzzz{/Control}");
    await expect.poll(() => el.innerText.trim()).toBe("Milk");
  });

  it("a_link_opens_beside_the_cursor_or_with_a_key", async () => {
    const { el } = await open();
    await press(el, "house keeper");
    expect(el.innerText).toContain("](https://example.org/house)");
    await expect
      .element(page.getByRole("button", { name: "Open example.org" }))
      .toBeVisible();
    await shot("link");
    await press(el, "Light the");
    expect(
      page.getByRole("button", { name: "Open example.org" }).elements(),
    ).toEqual([]);
    await press(el, "Lake house", ["Control"]);
    await expect
      .element(page.getByRole("textbox", { name: "Text of Lake house" }))
      .toBeVisible();
  });

  it("words_that_name_another_address_show_the_real_one", async () => {
    const { el } = await open(
      980,
      760,
      "Start\n\nLog in at [https://bank.example/in](https://example.org/x) or [here](https://example.net) or [a.example](https://example.com).",
    );
    expect(el.innerText).toContain("https://bank.example/in (example.org)");
    expect(el.innerText).not.toContain("example.net");
    expect(el.innerText).toContain("a.example (example.com)");
    const opened: string[] = [];
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
      this: HTMLAnchorElement,
    ) {
      opened.push(this.href);
    });
    await press(el, "bank.example", ["Control"]);
    expect(opened).toEqual([]);
    await expect
      .element(page.getByRole("button", { name: "Open example.org" }))
      .toBeVisible();
    await press(el, "bank.example", ["Control"]);
    expect(opened).toEqual(["https://example.org/x"]);
  });

  it("the_whole_note_can_show_its_markdown", async () => {
    const { el } = await open();
    await userEvent.click(page.getByRole("button", { name: "More" }));
    await userEvent.click(
      page.getByRole("menuitem", { name: "Show Markdown" }),
    );
    expect(el.innerText).toContain("**Friday at four**");
    expect(el.innerText).toContain("- [ ] Charger");
    await shot("markdown");
  });

  it("nothing_in_a_note_runs_or_loads", async () => {
    const loaded = performance.getEntriesByType("resource").length;
    const { el } = await open(
      980,
      760,
      '<img src="https://example.org/a.png" onerror="alert(1)"> <script>alert(1)</script>\n\n![b](https://example.org/b.png)\n\n[c](javascript:alert(1)) <https://user:pw@example.org>',
    );
    // The editor keeps the cursor apart from its own parts with pictures that have no address.
    expect(
      el.querySelectorAll("img[src], img[srcset], script, a, iframe, style"),
    ).toHaveLength(0);
    expect(el.innerText).toContain("[c](javascript:alert(1))");
    expect(el.innerText).toContain("onerror");
    await press(el, "javascript");
    expect(
      page.getByRole("button", { name: /^Open (?!a note)/ }).elements(),
    ).toEqual([]);
    expect(
      performance
        .getEntriesByType("resource")
        .slice(loaded)
        .filter(({ name }) => name.includes("example.org")),
    ).toEqual([]);
  });

  // Counts what the editor does for a letter, not its time: a busy machine is slow without a fault.
  it("typing_in_a_long_note_stays_quick", async ({ signal }) => {
    const part =
      "Some **bold** text with `code`, [a link](https://example.org) and [[Lake house]].\n\n- [ ] One\n  - Two\n\n## Part\n\n";
    const { parser } = markdown;
    if (!(parser instanceof MarkdownParser))
      throw new TypeError("not the Markdown parser");
    const read = vi.spyOn(parser, "parseInline");
    const styled = vi.spyOn(RangeValue.prototype, "range");
    const { el } = await open(
      980,
      760,
      `Start\n\n${part.repeat(Math.ceil((200 * 1024) / part.length))}`,
    );
    await press(el, "Start");
    await userEvent.keyboard("{End}");
    // Out of time, it must not hold the clock of the next test, or type there.
    signal.throwIfAborted();
    // The editor stops reading in the middle when that takes long. With its clock held it always ends.
    vi.spyOn(Date, "now").mockReturnValue(Date.now());
    // The editor reads the rest of a note it just opened while nobody types.
    for (let before = -1; before !== read.mock.calls.length;) {
      before = read.mock.calls.length;
      await new Promise((done) => setTimeout(done, 700));
    }
    let drawn = 0;
    const watch = new MutationObserver((changes) => (drawn += changes.length));
    watch.observe(el, {
      subtree: true,
      childList: true,
      characterData: true,
      attributes: true,
    });
    const most = { read: 0, styled: 0, drawn: 0 };
    for (let at = 0; at < 10; at++) {
      signal.throwIfAborted();
      read.mockClear();
      styled.mockClear();
      drawn = 0;
      // eslint-disable-next-line @typescript-eslint/no-deprecated -- types without a round trip to the test runner
      document.execCommand("insertText", false, "a");
      // What the editor does after a letter, and in the next frame.
      await new Promise(requestAnimationFrame);
      await new Promise(requestAnimationFrame);
      const letters = read.mock.calls.reduce(
        (sum, [text]) => sum + text.length,
        0,
      );
      most.read = Math.max(most.read, letters);
      most.styled = Math.max(most.styled, styled.mock.calls.length);
      most.drawn = Math.max(most.drawn, drawn);
    }
    watch.disconnect();
    // The paragraph is read again, what is in the window is styled again, and the line is drawn again.
    // For the whole note it would be 170,000 letters and 17,000 styles.
    expect(most.read).toBeLessThan(500);
    expect(most.styled).toBeLessThan(500);
    expect(most.styled).toBeGreaterThan(0);
    expect(most.drawn).toBeLessThan(10);
    expect(most.drawn).toBeGreaterThan(0);
  });

  const TABLE =
    "Who brings what:\n\n| What | Who | Cost |\n| --- | :-: | --: |\n| **Bread**, cheese | Kim | 12 |\n| Coffee |  | 7 |\n\nEnd";

  it("a_table_is_a_table_while_one_writes_in_it", async () => {
    const { el, saved, ui } = await open(980, 760, TABLE);
    expect(el.innerText).not.toMatch(/[|]|---/);
    const [kim, coffee, seven, twelve] = ["Kim", "Coffee", "7", "12"].map(
      (words) => placeOf(el, words),
    );
    if (!kim || !coffee || !seven || !twelve) throw new Error("no cells");
    // Columns stand under each other, and numbers end at one line.
    expect(kim.left).toBeGreaterThan(coffee.right);
    expect(Math.abs(seven.right - twelve.right)).toBeLessThan(1);
    await press(el, "Coffee");
    await userEvent.keyboard("{End}");
    await press(el, "Coffee");
    await userEvent.keyboard("{Tab}Sam{Tab}{Tab}Tea{Tab}Ada{Enter}");
    expect(el.innerText).not.toMatch(/[|]/);
    ui.getByRole("treeitem", { name: "Garden" }).click();
    await expect
      .poll(saved)
      .toBe(
        TABLE.replace(
          "| Coffee |  | 7 |",
          "| Coffee | Sam | 7 |\n| Tea | Ada |  |\n|  |  |  |",
        ),
      );
  });

  it("an_empty_cell_keeps_its_column", async () => {
    const { el, saved, ui } = await open(
      980,
      760,
      "| What | Who | Cost |\n| --- | --- | --: |\n| Tea | Kim | 12 |\n| Wood | | 18 |\n| Ice || 5 |\n\nEnd",
    );
    const [twelve, eighteen, five] = ["12", "18", "5"].map((words) =>
      placeOf(el, words),
    );
    if (!twelve || !eighteen || !five) throw new Error("no cells");
    expect(Math.abs(eighteen.right - twelve.right)).toBeLessThan(1);
    expect(Math.abs(five.right - twelve.right)).toBeLessThan(1);
    await press(el, "Wood");
    await userEvent.keyboard("{Tab}");
    // The cursor stands in the cell, not at the column after it.
    const root = el.getRootNode() as ShadowRoot & {
      getSelection?: () => Selection | null;
    };
    const at = (root.getSelection?.() ?? getSelection())?.anchorNode;
    expect(at?.parentElement?.closest(".cell")?.getAttribute("data-at")).toBe(
      "1",
    );
    await shot("empty-cell");
    await userEvent.keyboard("Ada");
    await press(el, "Ice");
    await userEvent.keyboard("{Tab}{Tab}{Shift>}{Tab}{/Shift}Sam");
    ui.getByRole("treeitem", { name: "Garden" }).click();
    await expect
      .poll(saved)
      .toMatch(/^\| Wood \| ?Ada ?\| 18 \|\n\| Ice \| ?Sam ?\| 5 \|$/m);
  });

  it("a_cell_keeps_its_edges", async () => {
    const { el, saved, ui } = await open(980, 760, TABLE);
    await press(el, "Coffee");
    await userEvent.keyboard("{Tab}{Tab}{ArrowLeft}{Backspace}{Backspace}");
    await userEvent.keyboard("1");
    ui.getByRole("treeitem", { name: "Garden" }).click();
    await expect.poll(saved).toBe(TABLE.replace("| 7 |", "| 17 |"));
  });

  it("a_quote_has_no_signs", async () => {
    const { el } = await open(980, 760, "> The key is\n> with **Ada**.\n\nEnd");
    expect(el.innerText).not.toContain(">");
    await press(el, "End");
    expect(el.innerText).not.toContain(">");
    await press(el, "The key");
    await userEvent.keyboard("{Home}{ArrowLeft}");
    expect(el.innerText).toContain("> The key");
  });

  it("the_menu_inserts_what_is_chosen", async () => {
    const { el, saved, ui } = await open(980, 760, "Start");
    await press(el, "Start");
    await userEvent.keyboard("{End}{Enter}/");
    await expect
      .element(page.getByRole("listbox", { name: "What to insert" }))
      .toBeVisible();
    await shot("menu");
    expect(await axeViolations(document.body)).toEqual([]);
    await userEvent.keyboard(
      "check{Enter}Tent{Enter}Stove{Enter}{Enter}/tab{Enter}What",
    );
    ui.getByRole("treeitem", { name: "Garden" }).click();
    await expect
      .poll(saved)
      .toBe(
        "Start\n- [ ] Tent\n- [ ] Stove\n\n| What |  |\n| --- | --- |\n|  |  |",
      );
  });

  it("a_slash_in_a_sentence_asks_nothing", async () => {
    const { el } = await open(980, 760, "Start");
    await press(el, "Start");
    await userEvent.keyboard("{End} and/or 1/2 https://a.b/c");
    expect(page.getByRole("listbox").elements()).toEqual([]);
    await userEvent.keyboard(" /he{Escape}llo{Enter}End");
    expect(el.innerText).toContain("/hello");
  });

  it("the_file_name_is_a_title_that_is_not_in_the_text", async () => {
    const plain = "\uFEFF- Milk\r\n- Bread  \n";
    const { el, server, saved, ui } = await open(980, 760, plain);
    await expect
      .element(page.getByRole("heading", { name: "Weekend", level: 1 }))
      .toBeVisible();
    await userEvent.click(
      page.getByRole("heading", { name: "Weekend", level: 1 }),
    );
    await expect
      .element(page.getByRole("dialog", { name: "Rename note" }))
      .toBeVisible();
    await userEvent.keyboard("{Escape}");
    await press(el, "Milk");
    let copied = "";
    el.addEventListener(
      "copy",
      (event) => (copied = event.clipboardData?.getData("text/plain") ?? ""),
      { once: true },
    );
    await userEvent.keyboard("{Control>}a{/Control}{Control>}c{/Control}");
    expect(copied.replaceAll("\r", "").replace("\uFEFF", "")).toBe(
      "- Milk\n- Bread  \n",
    );
    await userEvent.keyboard("{ArrowRight}!{Backspace}{Control>}s{/Control}");
    ui.getByRole("treeitem", { name: "Garden" }).click();
    await expect
      .element(page.getByRole("textbox", { name: "Text of Garden" }))
      .toBeVisible();
    expect(saved()).toBe(plain);
    expect(server.files.get(NOTE)?.version).toBe(1);
  });

  it("the_file_name_gives_way_without_moving_the_cursor", async () => {
    const { el } = await open(980, 500, "\n\n" + "Milk\n\n".repeat(60));
    const name = el.closest(".body")?.querySelector(".name");
    const body = bodyOf(el);
    await press(el, "Milk");
    const line = placeOf(el, "Milk");
    await userEvent.keyboard("{Control>}{Home}{/Control}# Food");
    expect(getComputedStyle(name as HTMLElement).visibility).toBe("hidden");
    await userEvent.keyboard("{ArrowDown}");
    expect(placeOf(el, "Milk").top - line.top).toBeLessThan(24);
    expect(placeOf(el, "Milk").top).toBeGreaterThanOrEqual(line.top);
    expect(body.scrollTop).toBe(0);
    // Once the person is somewhere else, the empty room goes.
    page.getByRole("button", { name: "More" }).element().focus();
    await expect.poll(() => body.querySelector(".name")).toBeNull();
    await expect
      .element(page.getByRole("heading", { name: "Food", level: 1 }))
      .toBeVisible();
  });

  it("the_title_is_in_the_header_once_it_is_scrolled_away", async () => {
    const { el } = await open(
      980,
      500,
      "# Weekend at the lake\n\n" + "Milk\n\n".repeat(60),
    );
    const body = bodyOf(el);
    const header = body.parentElement?.querySelector("header");
    if (!header) throw new Error("no header");
    expect(header.innerText).toMatch(/Trips\s*›\s*Weekend$/);
    body.scrollTop = 400;
    await expect
      .poll(() => header.querySelector(".heading")?.textContent)
      .toBe("Weekend at the lake");
    // Told once: a screen reader has the title in the text and the path in the header.
    expect(header.querySelector(".heading")?.getAttribute("aria-hidden")).toBe(
      "true",
    );
    body.scrollTop = 0;
    await expect.poll(() => header.querySelector(".heading")).toBeNull();
  });

  it("a_bar_styles_the_selection_and_undo_takes_it_back", async () => {
    const { el } = await open(980, 760, "One two three");
    await userEvent.dblClick(el, {
      position: { x: placeOf(el, "One tw").width - 6, y: 10 },
    });
    const bar = page.getByRole("toolbar", { name: "Format" });
    await expect.element(bar).toBeVisible();
    await userEvent.click(page.getByRole("button", { name: "Bold" }));
    expect(el.innerText).toContain("One **two** three");
    await shot("bar");
    expect(await axeViolations(document.body)).toEqual([]);
    await userEvent.click(page.getByRole("button", { name: "Bold" }));
    expect(el.innerText).toContain("One two three");
    await userEvent.keyboard("{Control>}i{/Control}");
    expect(el.innerText).toContain("One *two* three");
    await userEvent.keyboard("{Control>}zzz{/Control}");
    expect(el.innerText.trim()).toBe("One two three");
  });

  it("tab_moves_an_item_under_the_one_above", async () => {
    const { el, saved, ui } = await open(980, 760, "1. One\n2. Two");
    await press(el, "Two");
    await userEvent.keyboard("{Tab}");
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}{Tab}");
    ui.getByRole("treeitem", { name: "Garden" }).click();
    await expect.poll(saved).toBe("1. One\n   2. Two");
  });

  for (const [name, width, height] of [
    ["desktop", 1280, 900],
    ["phone", 390, 844],
  ] as const)
    for (const theme of ["light", "dark"] as const)
      it(`tables_pictures_and_quotes_belong_to_the_page: ${name} ${theme}`, async () => {
        document.documentElement.dataset["theme"] = theme;
        const { el } = await open(
          width,
          height,
          `${PLAN}\n![Far](https://example.org/a.png)\n`,
          true,
          true,
        );
        await expect
          .element(page.getByRole("img", { name: "The way from the station" }))
          .toBeVisible();
        expect(el.innerText).not.toMatch(/[|>]|!\[/);
        expect(
          [...el.querySelectorAll("img[src]")].every(
            (img) => !img.getAttribute("src")?.includes("example.org"),
          ),
        ).toBe(true);
        expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
        await shot(`rest-${name}-${theme}`);
      });
});
