import { afterEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/fonts.css";
import { uploads } from "../../src/upload.ts";
import { axeViolations } from "../../test/axe.ts";
import { fileId, problem } from "../../test/fixtures.ts";
import {
  BOOK,
  notePath,
  notesServer,
  openNotes,
} from "../../test/notes-server.ts";
// Loaded here, not while a test waits for it.
import "./note-code.ts";

const NOTE = fileId(10);
const TEXT = `# Garden in May

The beds are dug and the frame stands. This is how we want to plant them:



Water every evening until the beans are up.

- [x] Order beans
- [ ] Build a second frame
`;

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  for (const { id } of uploads.items) uploads.cancel(id);
  uploads.clear();
  vi.restoreAllMocks();
  delete document.documentElement.dataset["theme"];
  document.body.replaceChildren();
});

/** A drawn plan of beds, so that no real picture is needed. */
async function plan(name: string): Promise<File> {
  const canvas = new OffscreenCanvas(560, 200);
  const paint = canvas.getContext("2d");
  if (!paint) throw new Error("no canvas");
  const fill = (
    colour: string,
    ...box: [number, number, number, number]
  ): void => {
    paint.fillStyle = colour;
    paint.fillRect(...box);
  };
  fill("#dfe9d3", 0, 0, 560, 200);
  for (const x of [30, 205, 380]) fill("#8a6a4c", x, 30, 150, 140);
  for (const x of [50, 85, 120, 225, 260, 295]) fill("#4f8a4c", x, 45, 12, 110);
  for (const y of [50, 90, 130]) fill("#c9633f", 400, y, 110, 14);
  return new File([await canvas.convertToBlob()], name, { type: "image/png" });
}

/** Opens the note. Uploads wait for `go`, and those of the names in `refused` are too large. */
async function open(width = 980, height = 760, text = TEXT) {
  await page.viewport(width, height);
  const server = notesServer();
  server.books.push({
    id: BOOK,
    name: "Notes",
    own: true,
    shared: false,
    can_edit: true,
  });
  server.files.set(NOTE, { name: "Garden.md", parent: BOOK, text, version: 1 });
  server.files.set(fileId(11), {
    name: "Seeds.md",
    parent: BOOK,
    text: "Beans",
    version: 1,
  });
  const src = URL.createObjectURL(await plan("shown.png"));
  let go = (): void => undefined;
  let wait: Promise<void> | undefined;
  let refused = -1;
  let why = problem(
    413,
    "urn:stube:problem:payload-too-large",
    "Payload too large",
  );
  const { api } = server;
  server.api = {
    ...api,
    mediaUrl: () => src,
    fetch: async (path, init) => {
      const length = Number(new Headers(init?.headers).get("upload-length"));
      if (path === "/api/v1/uploads" && length > 500) await wait;
      if (length === refused) return why.clone();
      return api.fetch(path, init);
    },
  };
  document.body.style.margin = "0";
  const app = openNotes(server, notePath(NOTE));
  app.el.style.blockSize = "100vh";
  app.el.style.background = "var(--surface)";
  app.el.style.color = "var(--ink)";
  cleanup.push(
    () => app.unmount(),
    () => {
      URL.revokeObjectURL(src);
    },
  );
  const note = page.getByRole("textbox", { name: "Text of Garden" });
  await expect.element(note).toBeVisible();
  return {
    ...app,
    el: note.element() as HTMLElement,
    saved: () => server.files.get(NOTE)?.text,
    hold: () => {
      wait = new Promise((resolve) => (go = resolve));
    },
    go: () => {
      go();
      wait = undefined;
    },
    refuse: ({ size }: File, answer = why) => {
      refused = size;
      why = answer;
    },
  };
}

const data = (files: File[]): DataTransfer => {
  const transfer = new DataTransfer();
  for (const file of files) transfer.items.add(file);
  return transfer;
};
const paste = (el: HTMLElement, files: File[]) =>
  el.dispatchEvent(
    new ClipboardEvent("paste", {
      clipboardData: data(files),
      bubbles: true,
      cancelable: true,
    }),
  );
function dropOn(under: Element, files: File[], x: number, y: number): boolean {
  const at = {
    clientX: x,
    clientY: y,
    dataTransfer: data(files),
    bubbles: true,
    cancelable: true,
  };
  under.dispatchEvent(new DragEvent("dragover", at));
  return !under.dispatchEvent(new DragEvent("drop", at));
}
const lineOf = (el: HTMLElement, words: string): DOMRect => {
  const line = [...el.querySelectorAll(".cm-line")].find((one) =>
    one.textContent.includes(words),
  );
  if (!line) throw new Error(`"${words}" is not there`);
  return line.getBoundingClientRect();
};
/** Puts the cursor in the empty line below `words`. */
async function below(el: HTMLElement, words: string): Promise<void> {
  const box = el.getBoundingClientRect();
  const line = lineOf(el, words);
  await userEvent.click(el, {
    position: { x: 5, y: line.bottom - box.y + line.height / 4 },
  });
  await userEvent.keyboard("{ArrowDown}");
}

/** Keeps a picture for a review: `VITE_CAPTURE=../../.shots pnpm exec vitest run <this file>`. */
const shot = async (name: string): Promise<void> => {
  const out: unknown = import.meta.env["VITE_CAPTURE"];
  if (typeof out === "string")
    await page.screenshot({ path: `${out}/add-${name}.png` });
};

describe("Adding pictures to a note", () => {
  for (const [name, width, height] of [
    ["desktop", 980, 760],
    ["phone", 390, 844],
  ] as const)
    for (const theme of ["light", "dark"] as const)
      it(`a_picture_comes_where_the_cursor_is: ${name} ${theme}`, async () => {
        document.documentElement.dataset["theme"] = theme;
        const { el, saved, hold, go, refuse } = await open(width, height);
        const large = await plan("Whole garden.png");
        const bytes = new File([large, "more"], large.name, {
          type: large.type,
        });
        refuse(bytes);
        await below(el, "This is how");
        hold();
        paste(el, [await plan("image.png"), bytes]);
        const coming = page.getByRole("group", { name: /^Garden \d/ });
        await expect.element(coming).toBeVisible();
        expect(await axeViolations(document.body)).toEqual([]);
        expect(saved()).toBe(TEXT);
        await shot(`${name}-${theme}-coming`);
        go();
        const shown = page.getByRole("img", { name: /^Garden \d/ });
        await expect.element(shown).toBeVisible();
        await expect
          .element(page.getByText(/larger than this server takes/).first())
          .toBeVisible();
        expect(await axeViolations(document.body)).toEqual([]);
        await shot(`${name}-${theme}-done`);
        await userEvent.keyboard("{Control>}s{/Control}");
        await expect
          .poll(saved)
          .toMatch(/plant them:\n+!\[\[Garden [\d-]+\.png\]\]\n+Water every/);
        expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
      });

  it("a_drop_goes_where_it_was_let_go", async () => {
    const { el, saved } = await open(980, 760, "First\n\nSecond\n\nThird");
    const line = lineOf(el, "Second");
    const under = document.elementFromPoint(line.left + 20, line.top + 5) ?? el;
    expect(
      dropOn(
        under,
        [await plan("Beds.png")],
        line.right - 5,
        line.top + line.height / 2,
      ),
    ).toBe(true);
    await expect
      .element(page.getByRole("img", { name: "Beds.png" }))
      .toBeVisible();
    await userEvent.click(el, { position: { x: 5, y: 5 } });
    await userEvent.keyboard("{Control>}s{/Control}");
    await expect.poll(saved).toBe("First\n\nSecond\n![[Beds.png]]\n\nThird");
  });

  it("typing_goes_on_while_a_picture_comes", async () => {
    const { el, saved, hold, go } = await open(980, 760, "First\n\n");
    await userEvent.click(el, { position: { x: 5, y: 5 } });
    await userEvent.keyboard("{Control>}{End}{/Control}");
    hold();
    paste(el, [await plan("One.png"), await plan("Two.png")]);
    await expect
      .element(page.getByRole("group", { name: "One.png" }))
      .toBeVisible();
    await userEvent.keyboard("After them");
    go();
    await expect
      .element(page.getByRole("img", { name: "Two.png" }))
      .toBeVisible();
    await userEvent.keyboard(" too{Control>}s{/Control}");
    await expect
      .poll(saved)
      .toBe("First\n\n![[One.png]]\n![[Two.png]]\nAfter them too");
  });

  it("the_menu_offers_to_choose_one_and_undo_takes_it_back", async () => {
    const { el, saved } = await open(980, 760, "Start");
    const chooser =
      document.querySelector<HTMLInputElement>("input[type=file]");
    if (!chooser) throw new Error("no chooser");
    const asked = vi
      .spyOn(chooser, "click")
      .mockImplementation(() => undefined);
    await userEvent.click(el, { position: { x: 5, y: 5 } });
    await userEvent.keyboard("{End}{Enter}/pic{Enter}");
    await expect
      .element(page.getByRole("option", { name: "Picture from this device…" }))
      .toBeVisible();
    await shot("menu");
    expect(await axeViolations(document.body)).toEqual([]);
    await userEvent.keyboard("{Enter}");
    expect(asked).toHaveBeenCalledOnce();
    expect(el.innerText).not.toContain("![[");
    await userEvent.upload(chooser, await plan("Beds.png"));
    await expect
      .element(page.getByRole("img", { name: "Beds.png" }))
      .toBeVisible();
    await userEvent.keyboard("{Control>}s{/Control}");
    await expect.poll(saved).toBe("Start\n![[Beds.png]]\n");
    await userEvent.keyboard("{Control>}z{/Control}{Control>}s{/Control}");
    await expect.poll(saved).not.toContain("Beds");
  });

  it("the_buttons_of_a_failed_picture_work_with_the_keyboard", async () => {
    const { el, saved, refuse } = await open(980, 760, "Start\n");
    const large = await plan("Large.png");
    refuse(
      large,
      problem(500, "urn:stube:problem:internal", "The server had a problem"),
    );
    await userEvent.click(el, { position: { x: 5, y: 5 } });
    paste(el, [large]);
    const remove = page.getByRole("button", { name: "Remove", exact: true });
    await expect.element(remove).toBeVisible();
    await expect
      .element(page.getByRole("button", { name: "Try again" }))
      .toBeVisible();
    await shot("again");
    (remove.element() as HTMLElement).focus();
    await userEvent.keyboard("{Enter}");
    await expect
      .poll(() => page.getByRole("group", { name: "Large.png" }).elements())
      .toEqual([]);
    expect(document.activeElement?.classList.contains("cm-content")).toBe(true);
    expect(saved()).toBe("Start\n");
  });
});
