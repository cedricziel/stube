import { afterEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/fonts.css";
import { fileId, folderId } from "../../test/fixtures.ts";
import { BOOK, notePath, notesServer, openNotes } from "../../test/notes-server.ts";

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

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  vi.restoreAllMocks();
  delete document.documentElement.dataset["theme"];
  document.body.replaceChildren();
});

async function open(width = 980, height = 760, text = TEXT, canEdit = true) {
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
  document.body.style.margin = "0";
  const app = openNotes(server, notePath(NOTE));
  app.el.style.blockSize = "100vh";
  app.el.style.background = "var(--surface)";
  app.el.style.color = "var(--ink)";
  cleanup.push(() => app.unmount());
  const note = page.getByRole("textbox", { name: "Text of Weekend" });
  await expect.element(note).toBeVisible();
  const el = note.element() as HTMLElement;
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
  if (typeof out === "string") await page.screenshot({ path: `${out}/write-${name}.png` });
};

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
async function press(el: HTMLElement, words: string, modifiers: "Control"[] = []): Promise<void> {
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

describe("Writing in a note", () => {
  for (const [name, width, height] of [
    ["desktop", 980, 760],
    ["phone", 390, 844],
  ] as const)
    for (const theme of ["light", "dark"] as const)
      it(`a_note_is_a_page: ${name} ${theme}`, async () => {
        document.documentElement.dataset["theme"] = theme;
        const { el } = await open(width, height);
        for (const sign of ["**", "[ ]", "](", "[[", "```", "~~", "## "]) expect(el.innerText).not.toContain(sign);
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
    expect(el.innerText).toMatch(/\*\*Fri\S*X\S* ?a?X?t? four\*\*|\*\*Friday X?a?X?t?X? ?four\*\*/);
    ui.getByRole("treeitem", { name: "Garden" }).click();
    await expect.poll(() => saved()?.replace("X", "")).toBe(TEXT);
  });

  it("looking_around_saves_nothing", async () => {
    const { el, server, saved, ui } = await open();
    await press(el, "slow");
    await userEvent.keyboard("{ArrowDown}{ArrowDown}{Home}{End}{Control>}a{/Control}{ArrowLeft}");
    ui.getByRole("treeitem", { name: "Garden" }).click();
    await expect.element(page.getByRole("textbox", { name: "Text of Garden" })).toBeVisible();
    expect(saved()).toBe(TEXT);
    expect(server.log.filter((line) => /^PUT|^POST .*(?:files|uploads)/.test(line))).toEqual([]);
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
      .toBe(TEXT.replace("[ ] Charger", "[x] Charger").replace("[ ] Board", "[x] Board"));
  });

  it("enter_goes_on_with_a_list_and_ends_it", async () => {
    const { el } = await open(980, 760, "- [x] Milk");
    await press(el, "Milk");
    await userEvent.keyboard("{End}{Enter}Bread");
    await expect.element(page.getByRole("checkbox", { name: "Bread" })).not.toBeChecked();
    await userEvent.keyboard("{Enter}{Enter}Later");
    expect(page.getByRole("checkbox").elements()).toHaveLength(2);
    await userEvent.keyboard("{Control>}zzzzzz{/Control}");
    await expect.poll(() => el.innerText.trim()).toBe("Milk");
  });

  it("a_link_opens_beside_the_cursor_or_with_a_key", async () => {
    const { el } = await open();
    await press(el, "house keeper");
    expect(el.innerText).toContain("](https://example.org/house)");
    await expect.element(page.getByRole("button", { name: "Open example.org" })).toBeVisible();
    await shot("link");
    await press(el, "Light the");
    expect(page.getByRole("button", { name: "Open example.org" }).elements()).toEqual([]);
    await press(el, "Lake house", ["Control"]);
    await expect.element(page.getByRole("textbox", { name: "Text of Lake house" })).toBeVisible();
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
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) {
      opened.push(this.href);
    });
    await press(el, "bank.example", ["Control"]);
    expect(opened).toEqual([]);
    await expect.element(page.getByRole("button", { name: "Open example.org" })).toBeVisible();
    await press(el, "bank.example", ["Control"]);
    expect(opened).toEqual(["https://example.org/x"]);
  });

  it("the_whole_note_can_show_its_markdown", async () => {
    const { el } = await open();
    await userEvent.click(page.getByRole("button", { name: "More" }));
    await userEvent.click(page.getByRole("menuitem", { name: "Show Markdown" }));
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
    expect(el.querySelectorAll("img[src], img[srcset], script, a, iframe, style")).toHaveLength(0);
    expect(el.innerText).toContain("[c](javascript:alert(1))");
    expect(el.innerText).toContain("onerror");
    await press(el, "javascript");
    expect(page.getByRole("button", { name: /^Open (?!a note)/ }).elements()).toEqual([]);
    expect(
      performance
        .getEntriesByType("resource")
        .slice(loaded)
        .filter(({ name }) => name.includes("example.org")),
    ).toEqual([]);
  });

  it("typing_in_a_long_note_stays_quick", async () => {
    const part =
      "Some **bold** text with `code`, [a link](https://example.org) and [[Lake house]].\n\n- [ ] One\n  - Two\n\n## Part\n\n";
    const { el } = await open(980, 760, `Start\n\n${part.repeat(Math.ceil((200 * 1024) / part.length))}`);
    await press(el, "Start");
    await userEvent.keyboard("{End}");
    const took: number[] = [];
    for (let at = 0; at < 60; at++) {
      const from = performance.now();
      // eslint-disable-next-line @typescript-eslint/no-deprecated -- types without a round trip to the test runner
      document.execCommand("insertText", false, "a");
      // Reading the layout counts what the browser has to do for the next frame.
      await new Promise(requestAnimationFrame);
      el.getBoundingClientRect();
      took.push(performance.now() - from);
    }
    took.sort((a, b) => a - b);
    console.info(`typing: middle ${String(took[30]?.toFixed(1))} ms, slowest ${String(took[59]?.toFixed(1))} ms`);
    expect(took[54]).toBeLessThan(50);
  });
});
