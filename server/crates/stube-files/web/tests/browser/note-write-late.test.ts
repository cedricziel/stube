import { afterEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { fileId } from "../../test/fixtures.ts";
import {
  BOOK,
  notePath,
  notesServer,
  openNotes,
} from "../../test/notes-server.ts";
// Loaded here, not while a test waits for it.
import "./note-code.ts";

// The editor looks once, when it is loaded, whether it runs on an iPhone.
vi.hoisted(() => {
  const is = {
    vendor: "Apple Computer, Inc.",
    userAgent: "iPhone Version/26.0 Mobile/15E148 Safari/604.1",
  };
  for (const [name, value] of Object.entries(is))
    Object.defineProperty(navigator, name, { value, configurable: true });
});

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
});

const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

const KEYS = {
  Enter: [13, "insertParagraph", "insertParagraph"],
  Backspace: [8, "deleteContentBackward", "delete"],
  Delete: [46, "deleteContentForward", "forwardDelete"],
} as const;
type Key = keyof typeof KEYS;

/** Changes the text as the browser does, and not as a key that the editor would see. */
function edit(command: string, data?: string): void {
  // eslint-disable-next-line @typescript-eslint/no-deprecated -- the one way to do that without a real key
  document.execCommand(command, false, data);
}

async function open() {
  await page.viewport(390, 844);
  const server = notesServer();
  server.books.push({
    id: BOOK,
    name: "Notes",
    own: true,
    shared: false,
    can_edit: true,
  });
  server.files.set(fileId(10), {
    name: "Garden.md",
    parent: BOOK,
    text: "Garden\n\nBeans in May",
    version: 1,
  });
  const app = openNotes(server, notePath(fileId(10)));
  cleanup.push(() => app.unmount());
  const note = page.getByRole("textbox", { name: "Text of Garden" });
  await expect.element(note).toBeVisible();
  const el = note.element() as HTMLElement;
  el.focus();
  const words = [...el.querySelectorAll(".cm-line")].at(-1)?.firstChild;
  if (!words) throw new Error("no text");
  // Between "Beans" and " in May".
  document
    .getSelection()
    ?.collapse(words.nodeType === Node.TEXT_NODE ? words : words.firstChild, 5);
  await pause(50);
  return {
    /** The phone tells that a key went down. */
    down: (key: Key): void => {
      el.dispatchEvent(
        new KeyboardEvent("keydown", {
          key,
          // eslint-disable-next-line @typescript-eslint/no-deprecated -- the editor reads the code
          keyCode: KEYS[key][0],
          bubbles: true,
          cancelable: true,
        }),
      );
    },
    /** The phone changes the text for it, unless it is told not to. */
    act: (key: Key): void => {
      const [, inputType, command] = KEYS[key];
      if (
        el.dispatchEvent(
          new InputEvent("beforeinput", {
            inputType,
            bubbles: true,
            cancelable: true,
          }),
        )
      )
        edit(command);
    },
    type: (data: string): void => {
      el.dispatchEvent(
        new InputEvent("beforeinput", {
          inputType: "insertText",
          data,
          bubbles: true,
          cancelable: true,
        }),
      );
      edit("insertText", data);
    },
    /** The last paragraph, with | for every new line. */
    text: (): string =>
      [...el.querySelectorAll(".cm-line")]
        .slice(2)
        .map((line) => line.textContent)
        .join("|"),
  };
}

for (const [key, text] of [
  ["Enter", "Beans|in May"],
  ["Backspace", "Bean in May"],
  ["Delete", "Beansin May"],
] as const) {
  it(`a_key_the_phone_tells_about_late_counts_once: ${key}`, async () => {
    const { down, act, text: now } = await open();
    down(key);
    await pause(120);
    act(key);
    await pause(50);
    expect(now()).toBe(text);
  });

  it(`a_key_the_phone_tells_about_in_time_counts_once: ${key}`, async () => {
    const { down, act, text: now } = await open();
    down(key);
    act(key);
    await pause(120);
    expect(now()).toBe(text);
  });
}

it("every_key_counts_once_when_several_come_late", async () => {
  const { down, act, text } = await open();
  for (let n = 0; n < 3; n++) {
    down("Enter");
    await pause(80);
    act("Enter");
  }
  down("Enter");
  act("Enter");
  await pause(80);
  expect(text()).toBe("Beans||||in May");
});

it("a_key_held_down_loses_nothing_after_one_the_phone_never_told_about", async () => {
  const { down, act, text } = await open();
  down("Backspace");
  await pause(80);
  // Faster than the editor's 50 ms, so that it could not make up for one that was refused.
  for (let n = 0; n < 3; n++) {
    down("Backspace");
    act("Backspace");
    await pause(20);
  }
  await pause(80);
  expect(text()).toBe("B in May");
});

it("a_new_line_without_a_key_counts_some_time_after_one_the_phone_never_told_about", async () => {
  const { down, act, text } = await open();
  down("Enter");
  await pause(1100);
  act("Enter");
  await pause(80);
  expect(text()).toBe("Beans||in May");
});

it("a_key_counts_after_one_the_phone_never_told_about", async () => {
  const { down, act, type, text } = await open();
  down("Enter");
  await pause(80);
  down("Enter");
  act("Enter");
  await pause(80);
  expect(text()).toBe("Beans||in May");
  // A new line without a key, as dictation makes it.
  type("a");
  await pause(20);
  act("Enter");
  await pause(80);
  expect(text()).toBe("Beans||a|in May");
});

it("a_new_line_without_a_key_counts_right_after_one_with_a_key", async () => {
  const { down, act, text } = await open();
  down("Enter");
  act("Enter");
  await pause(20);
  act("Enter");
  await pause(80);
  expect(text()).toBe("Beans||in May");
});
