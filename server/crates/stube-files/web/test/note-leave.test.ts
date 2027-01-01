import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import "../src/NoteEditor.svelte";
import { axeViolations } from "./axe.ts";
import { problem } from "./fixtures.ts";
import { DOCS, NOTE } from "./note-server.ts";
import { FOLDER, edit, editInList, open } from "./note-window.ts";
import { saveNow, textOf, write } from "./writing.ts";

type Win = ReturnType<typeof open>;
const LIST = [["edit"], DOCS.id, FOLDER, `/folder/${DOCS.id}`] as const;
const REFUSED = problem(403, "urn:stube:problem:forbidden");

const press = (win: Win, name: string): void => {
  fireEvent.click(win.ui.getByRole("button", { name }));
};
const toast = (win: Win) => win.ctx.calls.toast.at(-1)?.message;
const closed = (win: Win): Promise<void> =>
  waitFor(() => {
    expect(win.ui.queryByRole("dialog")).toBeNull();
  });
const question = (win: Win) =>
  win.ui.findByRole("dialog", { name: "Leave without saving?" });
const settle = () => new Promise((resolve) => setTimeout(resolve, 30));
function visibility(state: "hidden" | "visible"): void {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue(state);
  vi.spyOn(document, "hidden", "get").mockReturnValue(state === "hidden");
  document.dispatchEvent(new Event("visibilitychange"));
}
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("Closing the editor", () => {
  it("closing_saves_one_version", async () => {
    const win = open(...LIST);
    await editInList(win, "# Finish");
    press(win, "Close");
    await waitFor(() => {
      expect(win.file).toMatchObject({ text: "# Finish", version: 2 });
    });
    expect(win.server.puts.map((put) => put.ifMatch)).toEqual(['"1"']);
    expect(win.server.creates).toEqual([]);
    await waitFor(() => {
      expect(toast(win)).toBe("Saved Route.MD.");
    });
    expect(win.ui.getByRole("button", { name: "Edit note" })).toBeTruthy();
  });

  it("text_typed_during_a_save_is_saved_too", async () => {
    const win = open(...LIST);
    const editor = await editInList(win, "# One");
    let release = (): void => undefined;
    win.server.state.hold = new Promise<void>((resolve) => {
      release = resolve;
    });
    press(win, "Save note");
    await win.ui.findByText("Saving…");
    write(editor, "# Two");
    press(win, "Close");
    release();
    await waitFor(() => {
      expect(win.file).toMatchObject({ text: "# Two", version: 3 });
    });
    expect(win.server.creates).toEqual([]);
  });

  it("an_unchanged_note_makes_no_version", async () => {
    const win = open(...LIST);
    const editor = await editInList(win, "# Other");
    write(editor, "# Start");
    visibility("hidden");
    press(win, "Close");
    expect(
      await win.ui.findByRole("button", { name: "Edit note" }),
    ).toBeTruthy();
    expect(win.server.puts).toEqual([]);
    expect(win.ctx.calls.toast).toEqual([]);
  });

  it("a_discarded_draft_is_not_saved", async () => {
    const win = open(...LIST);
    await editInList(win, "# Never");
    press(win, "Discard draft");
    press(win, "Discard");
    await closed(win);
    await settle();
    expect(win.server.puts).toEqual([]);
    expect(win.ui.getByRole("button", { name: "Edit note" })).toBeTruthy();
  });

  it("someone_elses_change_is_kept", async () => {
    const win = open(...LIST);
    await editInList(win, "# Mine");
    Object.assign(win.file, { text: "# Theirs", version: 2 });
    press(win, "Close");
    await waitFor(() => {
      expect(win.server.files.size).toBe(2);
    });
    expect(
      [...win.server.files.values()].map(({ name, text }) => [name, text]),
    ).toEqual([
      ["Route.MD", "# Theirs"],
      ["Route (1).MD", "# Mine"],
    ]);
    await waitFor(() => {
      expect(toast(win)).toContain("Your text is saved as Route (1).MD.");
    });
  });

  it.each([
    [
      "view only",
      () => problem(403, "urn:stube:problem:forbidden"),
      "You can view this note but not change it.",
    ],
    [
      "no access",
      () => problem(404, "urn:stube:problem:not-found"),
      "You can no longer open this note.",
    ],
    [
      "full",
      () => problem(507, "urn:stube:problem:insufficient-storage"),
      "There isn't enough storage space.",
    ],
    [
      "offline",
      () => {
        throw new TypeError("Failed to fetch");
      },
      "Stube didn't confirm the save.",
    ],
  ] as const)("a_refused_save_keeps_the_draft (%s)", async (_, answer, why) => {
    const win = open(...LIST);
    await editInList(win, "# Kept");
    win.server.state.fail = answer;
    press(win, "Close");
    await waitFor(() => {
      expect(toast(win)).toContain(why);
    });
    expect(win.file).toMatchObject({ text: "# Start", version: 1 });
    expect(win.server.creates).toEqual([]);
    press(win, "Resume note");
    expect(
      textOf(await win.ui.findByRole("textbox", { name: /^Text of/ })),
    ).toBe("# Kept");
  });

  it("an_emptied_note_is_not_saved", async () => {
    const win = open(...LIST);
    await editInList(win, "");
    press(win, "Close");
    await waitFor(() => {
      expect(toast(win)).toContain("An empty note is not saved");
    });
    expect(win.server.puts).toEqual([]);
    expect(win.ui.getByRole("button", { name: "Resume note" })).toBeTruthy();
  });
});

describe("Leaving the note", () => {
  it("leaving_the_page_saves", async () => {
    const win = open(["edit"], DOCS.id, FOLDER);
    await edit(win, "# Finish");
    win.ctx.navigate(`/folder/${DOCS.id}`);
    await win.ui.findByRole("option", { name: /Route/ });
    expect(win.file).toMatchObject({ text: "# Finish", version: 2 });
    expect(win.server.puts).toHaveLength(1);
    expect(win.ui.queryByRole("dialog")).toBeNull();
  });

  it("closing_the_preview_saves", async () => {
    const win = open(["edit"], DOCS.id, FOLDER, `/folder/${DOCS.id}`);
    await win.ui.findByRole("option", { name: /Route/ });
    const list = win.ui.getByRole("listbox");
    list.focus();
    fireEvent.keyDown(list, { key: "Home" });
    fireEvent.keyDown(list, { key: " " });
    const preview = await win.ui.findByRole("region", {
      name: "Preview of Route.MD",
    });
    const editor = await edit({ ui: within(preview) }, "# Finish");
    // Keys that close a preview are the text's own here.
    fireEvent.keyDown(editor, { key: " " });
    fireEvent.keyDown(editor, { key: "Escape" });
    win.server.state.fail = () => REFUSED.clone();
    press(win, "Close preview");
    const dialog = await question(win);
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Keep editing" }),
    );
    expect(
      textOf(await win.ui.findByRole("textbox", { name: /^Text of/ })),
    ).toBe("# Finish");
    win.server.state.fail = undefined;
    press(win, "Close preview");
    await waitFor(() => {
      expect(
        win.ui.queryByRole("button", { name: "Close preview" }),
      ).toBeNull();
    });
    expect(win.file).toMatchObject({ text: "# Finish", version: 2 });
  });

  it("words_typed_while_leaving_are_saved_too", async () => {
    const win = open(["edit"], DOCS.id, FOLDER);
    const editor = await edit(win, "# One");
    let release = (): void => undefined;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const hold = vi.fn(() => held);
    Object.defineProperty(win.server.state, "hold", { get: hold });
    win.ctx.navigate(`/folder/${DOCS.id}`);
    // Until the first text is on its way.
    await waitFor(() => {
      expect(hold).toHaveBeenCalled();
    });
    write(editor, "# Two");
    release();
    await win.ui.findByRole("option", { name: /Route/ });
    expect(win.file).toMatchObject({ text: "# Two", version: 3 });
    expect(win.ui.queryByRole("dialog")).toBeNull();
  });

  it("a_refused_save_asks_before_the_text_goes", async () => {
    const win = open(["edit"], DOCS.id, FOLDER);
    await edit(win, "# Kept");
    win.server.state.fail = () => REFUSED.clone();
    win.ctx.navigate(`/folder/${DOCS.id}`);
    let dialog = await question(win);
    expect(
      within(dialog).getByText(/You can view this note but not change it/),
    ).toBeTruthy();
    expect(await axeViolations(dialog)).toEqual([]);
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Keep editing" }),
    );
    await waitFor(() => {
      expect(win.ctx.calls.navigate.at(-1)?.path).toBe(`/file/${NOTE}`);
    });
    expect(textOf(win.ui.getByRole("textbox", { name: /^Text of/ }))).toBe(
      "# Kept",
    );

    win.ctx.navigate(`/folder/${DOCS.id}`);
    dialog = await question(win);
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Leave without saving" }),
    );
    await win.ui.findByRole("option", { name: /Route/ });
    expect(win.file).toMatchObject({ text: "# Start", version: 1 });
  });

  it.each(["page", "dialog"])(
    "closing_the_window_saves_or_asks (%s)",
    async (where) => {
      const win = where === "page" ? open(["edit"]) : open(...LIST);
      await (where === "page" ? edit : editInList)(win, "# Kept");
      win.server.state.fail = () => REFUSED.clone();
      win.ctx.window.close();
      fireEvent.click(
        within(await question(win)).getByRole("button", {
          name: "Keep editing",
        }),
      );
      await settle();
      expect(win.ctx.calls.window).not.toContainEqual(["close"]);
      win.server.state.fail = undefined;
      win.ctx.window.close();
      await waitFor(() => {
        expect(win.ctx.calls.window).toContainEqual(["close"]);
      });
      expect(win.file).toMatchObject({ text: "# Kept", version: 2 });
    },
  );

  it("a_host_that_does_not_wait_keeps_the_window", async () => {
    const win = open(["edit"]);
    const guards = vi.spyOn(win.ctx.window, "onBeforeClose");
    await edit(win, "# Kept");
    win.server.state.fail = () => REFUSED.clone();
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const answered = vi.fn();
    void Promise.resolve(guards.mock.calls.at(-1)?.[0]()).then(answered);
    // Hub closes the page itself when nobody answered within five seconds.
    await vi.advanceTimersByTimeAsync(3999);
    expect(answered).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(answered).toHaveBeenCalledExactlyOnceWith(false);
    vi.useRealTimers();
    const dialog = await question(win);
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Leave without saving" }),
    );
    await waitFor(() => {
      expect(win.ctx.calls.window).toContainEqual(["close"]);
    });
  });

  it("reloading_asks_while_text_is_unsaved", async () => {
    const win = open(["edit"]);
    const reload = () => {
      const event = new Event("beforeunload", { cancelable: true });
      dispatchEvent(event);
      return event.defaultPrevented;
    };
    const editor = await edit(win, "# Start");
    expect(reload()).toBe(false);
    write(editor, "# Kept");
    expect(reload()).toBe(true);
  });
});

describe("Putting the app away", () => {
  it("going_to_the_background_saves", async () => {
    const win = open(["edit"]);
    await edit(win, "# On the way");
    visibility("hidden");
    await waitFor(() => {
      expect(win.file).toMatchObject({ text: "# On the way", version: 2 });
    });
    expect(win.server.puts).toHaveLength(1);
  });

  it("coming_back_continues_from_the_saved_version", async () => {
    const win = open(["edit"]);
    const editor = await edit(win, "# One");
    visibility("hidden");
    await win.ui.findByText("Saved");
    visibility("visible");
    write(editor, "# Two");
    saveNow(editor);
    await waitFor(() => {
      expect(win.file).toMatchObject({ text: "# Two", version: 3 });
    });
    expect(win.server.puts.map((put) => put.ifMatch)).toEqual(['"1"', '"2"']);
    expect(win.server.creates).toEqual([]);
  });
});
