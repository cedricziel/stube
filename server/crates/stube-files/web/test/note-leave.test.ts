import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { axeViolations } from "./axe.ts";
import { HOME, folder, node, problem } from "./fixtures.ts";
import { DOCS, NOTE } from "./note-server.ts";
import { edit, open } from "./note-window.ts";

type Win = ReturnType<typeof open>;
const FOLDER = folder(DOCS, [node(NOTE, "Route.MD")], [node(HOME, "")]);
const REFUSED = problem(403, "urn:stube:problem:forbidden");

const press = (win: Win, name: string): void => {
  fireEvent.click(win.ui.getByRole("button", { name }));
};
const toast = (win: Win) => win.ctx.calls.toast.at(-1)?.message;
const closed = (win: Win): Promise<void> =>
  waitFor(() => {
    expect(win.ui.queryByRole("dialog")).toBeNull();
  });
const question = (win: Win) => win.ui.findByRole("dialog", { name: "Leave without saving?" });
const settle = () => new Promise((resolve) => setTimeout(resolve, 30));
function visibility(state: "hidden" | "visible"): void {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue(state);
  document.dispatchEvent(new Event("visibilitychange"));
}
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("Closing the editor", () => {
  it("closing_saves_one_version", async () => {
    const win = open(["edit"]);
    await edit(win, "# Finish");
    press(win, "Close");
    expect(await win.ui.findByRole("heading", { name: "Finish" })).toBeTruthy();
    expect(win.file).toMatchObject({ text: "# Finish", version: 2 });
    expect(win.server.puts.map((put) => put.ifMatch)).toEqual(['"1"']);
    expect(win.server.creates).toEqual([]);
    expect(toast(win)).toBe("Saved Route.MD.");
    expect(win.ui.getByRole("button", { name: "Edit note" })).toBeTruthy();
  });

  it("text_typed_during_a_save_is_saved_too", async () => {
    const win = open(["edit"]);
    const editor = await edit(win, "# One");
    let release = (): void => undefined;
    win.server.state.hold = new Promise<void>((resolve) => {
      release = resolve;
    });
    press(win, "Save note");
    await win.ui.findByText("Saving…");
    fireEvent.input(editor, { target: { value: "# Two" } });
    press(win, "Close");
    release();
    await waitFor(() => {
      expect(win.file).toMatchObject({ text: "# Two", version: 3 });
    });
    expect(win.server.creates).toEqual([]);
  });

  it("an_unchanged_note_makes_no_version", async () => {
    const win = open(["edit"], DOCS.id, FOLDER);
    const editor = await edit(win, "# Other");
    fireEvent.input(editor, { target: { value: "# Start" } });
    visibility("hidden");
    press(win, "Close");
    expect(await win.ui.findByRole("button", { name: "Edit note" })).toBeTruthy();
    win.ctx.navigate(`/folder/${DOCS.id}`);
    await win.ui.findByRole("option", { name: /Route/ });
    expect(win.server.puts).toEqual([]);
    expect(win.ctx.calls.toast).toEqual([]);
  });

  it("a_discarded_draft_is_not_saved", async () => {
    const win = open(["edit"]);
    await edit(win, "# Never");
    press(win, "Discard draft");
    press(win, "Discard");
    await closed(win);
    await settle();
    expect(win.server.puts).toEqual([]);
    expect(win.ui.getByRole("button", { name: "Edit note" })).toBeTruthy();
  });

  it("someone_elses_change_is_kept", async () => {
    const win = open(["edit"]);
    await edit(win, "# Mine");
    Object.assign(win.file, { text: "# Theirs", version: 2 });
    press(win, "Close");
    expect(await win.ui.findByRole("heading", { name: "Theirs" })).toBeTruthy();
    expect([...win.server.files.values()].map(({ name, text }) => [name, text])).toEqual([
      ["Route.MD", "# Theirs"],
      ["Route (1).MD", "# Mine"],
    ]);
    expect(toast(win)).toContain("Your text is saved as Route (1).MD.");
  });

  it.each([
    ["view only", () => problem(403, "urn:stube:problem:forbidden"), "You can view this note but not change it."],
    ["no access", () => problem(404, "urn:stube:problem:not-found"), "You can no longer open this note."],
    ["full", () => problem(507, "urn:stube:problem:insufficient-storage"), "There isn't enough storage space."],
    ["offline", () => { throw new TypeError("Failed to fetch"); }, "Stube didn't confirm the save."],
  ] as const)("a_refused_save_keeps_the_draft (%s)", async (_, answer, why) => {
    const win = open(["edit"]);
    await edit(win, "# Kept");
    win.server.state.fail = answer;
    press(win, "Close");
    await waitFor(() => {
      expect(toast(win)).toContain(why);
    });
    expect(win.file).toMatchObject({ text: "# Start", version: 1 });
    expect(win.server.creates).toEqual([]);
    press(win, "Resume note");
    expect(await win.ui.findByDisplayValue("# Kept")).toBeTruthy();
  });

  it("an_emptied_note_is_not_saved", async () => {
    const win = open(["edit"]);
    await edit(win, "");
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
    const preview = await win.ui.findByRole("region", { name: "Preview of Route.MD" });
    await edit({ ...win, ui: within(preview) }, "# Finish");
    // The refused save of the closed editor is tried again when the preview goes.
    win.server.state.fail = () => REFUSED.clone();
    press(win, "Close");
    await within(preview).findByRole("button", { name: "Resume note" });
    press(win, "Close preview");
    const dialog = await question(win);
    fireEvent.click(within(dialog).getByRole("button", { name: "Keep editing" }));
    expect(await win.ui.findByDisplayValue("# Finish")).toBeTruthy();
    win.server.state.fail = undefined;
    press(win, "Close");
    press(win, "Close preview");
    await waitFor(() => {
      expect(win.ui.queryByRole("button", { name: "Close preview" })).toBeNull();
    });
    expect(win.file).toMatchObject({ text: "# Finish", version: 2 });
  });

  it("words_typed_while_leaving_are_saved_too", async () => {
    const win = open(["edit"], DOCS.id, FOLDER);
    const editor = await edit(win, "# One");
    let release = (): void => undefined;
    win.server.state.hold = new Promise<void>((resolve) => {
      release = resolve;
    });
    win.ctx.navigate(`/folder/${DOCS.id}`);
    await win.ui.findByText("Saving…");
    fireEvent.input(editor, { target: { value: "# Two" } });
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
    expect(within(dialog).getByText(/You can view this note but not change it/)).toBeTruthy();
    expect(await axeViolations(dialog)).toEqual([]);
    fireEvent.click(within(dialog).getByRole("button", { name: "Keep editing" }));
    await waitFor(() => {
      expect(win.ctx.calls.navigate.at(-1)?.path).toBe(`/file/${NOTE}`);
    });
    expect(win.ui.getByDisplayValue("# Kept")).toBeTruthy();

    win.ctx.navigate(`/folder/${DOCS.id}`);
    dialog = await question(win);
    fireEvent.click(within(dialog).getByRole("button", { name: "Leave without saving" }));
    await win.ui.findByRole("option", { name: /Route/ });
    expect(win.file).toMatchObject({ text: "# Start", version: 1 });
  });

  it("closing_the_window_saves_or_asks", async () => {
    const win = open(["edit"]);
    await edit(win, "# Kept");
    win.server.state.fail = () => REFUSED.clone();
    win.ctx.window.close();
    fireEvent.click(within(await question(win)).getByRole("button", { name: "Keep editing" }));
    await settle();
    expect(win.ctx.calls.window).not.toContainEqual(["close"]);
    win.server.state.fail = undefined;
    win.ctx.window.close();
    await waitFor(() => {
      expect(win.ctx.calls.window).toContainEqual(["close"]);
    });
    expect(win.file).toMatchObject({ text: "# Kept", version: 2 });
  });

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
    fireEvent.click(within(dialog).getByRole("button", { name: "Leave without saving" }));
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
    fireEvent.input(editor, { target: { value: "# Kept" } });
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
    await win.ui.findByText("Saved Route.MD.");
    visibility("visible");
    fireEvent.input(editor, { target: { value: "# Two" } });
    press(win, "Close");
    await waitFor(() => {
      expect(win.file).toMatchObject({ text: "# Two", version: 3 });
    });
    expect(win.server.puts.map((put) => put.ifMatch)).toEqual(['"1"', '"2"']);
    expect(win.server.creates).toEqual([]);
  });
});
