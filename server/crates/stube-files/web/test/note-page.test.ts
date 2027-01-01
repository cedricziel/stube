import { pathId } from "../src/api.ts";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { PAUSE_MS } from "../src/notes/pace.ts";
import { axeViolations } from "./axe.ts";
import { problem } from "./fixtures.ts";
import { DOCS, NOTE } from "./note-server.ts";
import { NOTES, edit, open } from "./note-window.ts";
import { saveNow, textOf, write } from "./writing.ts";

const press = (win: ReturnType<typeof open>, name: string): void => {
  fireEvent.click(win.ui.getByRole("button", { name }));
};
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});
/** Until the page asked what the person may do, and drew the answer. */
const asked = async (win: ReturnType<typeof open>): Promise<void> => {
  await win.ui.findByRole("heading", { name: "Start" });
  await waitFor(() => {
    expect(
      win.ctx.calls.api.filter((call) => call === "POST /api/v1/authz/check"),
    ).toHaveLength(2);
  });
  await new Promise((resolve) => setTimeout(resolve, 20));
};

const name = (win: ReturnType<typeof open>) =>
  win.el.querySelector(".bar .name")?.textContent;

describe("Writing in a note's page", () => {
  it("what_is_typed_is_saved_in_the_file", async () => {
    vi.useFakeTimers({
      toFake: ["setTimeout", "clearTimeout", "Date"],
      shouldAdvanceTime: true,
    });
    const win = open(["edit"]);
    const editor = await win.ui.findByRole("textbox", {
      name: "Text of Route",
    });
    // Somebody who only looks gets no keyboard and makes no version.
    expect(editor.contains(document.activeElement)).toBe(false);
    expect(win.ui.queryByRole("button", { name: "Edit note" })).toBeNull();
    write(editor, "# Finish");
    await win.ui.findByText("Saving…");
    expect(await axeViolations(win.el)).toEqual([]);
    await vi.advanceTimersByTimeAsync(PAUSE_MS);
    await win.ui.findByText("Saved");
    expect(win.file).toMatchObject({ text: "# Finish", version: 2 });
    expect(win.server.creates).toEqual([]);
    expect(win.ctx.calls.toast).toEqual([]);
  });

  it("a_box_ticked_before_the_page_can_be_written_in_stays", async () => {
    const win = open(["edit"]);
    win.file.text = "- [ ] Milk";
    // Drawn for reading first; the editor is still on its way.
    const box = await win.ui.findByRole<HTMLInputElement>("checkbox", {
      name: "Milk",
    });
    expect(win.ui.queryByRole("textbox")).toBeNull();
    fireEvent.click(box);
    const editor = await win.ui.findByRole("textbox", { name: /^Text of/ });
    expect(textOf(editor)).toBe("- [x] Milk");
    expect(win.file).toMatchObject({ text: "- [x] Milk", version: 2 });
  });

  it("a_viewer_only_reads", async () => {
    const win = open(["view"]);
    await asked(win);
    expect(win.ui.queryByRole("textbox")).toBeNull();
  });

  it("access_that_ended_while_writing_keeps_the_text", async () => {
    const win = open(["edit"]);
    const editor = await edit(win, "# Kept");
    win.server.state.fail = () => problem(403, "urn:stube:problem:forbidden");
    saveNow(editor);
    await win.ui.findByText(/You can view this note but not change it/);
    expect(win.file.text).toBe("# Start");
    expect(textOf(editor)).toBe("# Kept");
  });

  it("a_note_shared_alone_is_saved_in_place", async () => {
    const win = open(["edit"], null);
    saveNow(await edit(win, "# Together"));
    await win.ui.findByText("Saved");
    expect(win.file.text).toBe("# Together");
    expect(win.server.creates).toEqual([]);
  });

  it("other_lines_of_somebody_else_are_added", async () => {
    const win = open(["edit"]);
    win.file.text = "# Start\n\nOne\n\nTwo";
    const editor = await edit(win, "# Start\n\nOne\n\nTwo and more");
    Object.assign(win.file, { text: "# Start\n\nFirst\n\nTwo", version: 2 });
    saveNow(editor);
    await waitFor(() => {
      expect(win.file.text).toBe("# Start\n\nFirst\n\nTwo and more");
    });
    await waitFor(() => {
      expect(textOf(editor)).toBe(win.file.text);
    });
    expect(win.server.creates).toEqual([]);
  });

  it("the_same_line_changed_twice_goes_on_in_a_file_of_its_own", async () => {
    const win = open(["edit"]);
    const editor = await edit(win, "# Mine");
    Object.assign(win.file, { text: "# Theirs", version: 2 });
    saveNow(editor);
    await waitFor(() => {
      expect(name(win)).toBe("Route (1).MD");
    });
    expect(win.ui.getByRole("textbox", { name: "Text of Route (1)" })).toBe(
      editor,
    );
    write(editor, "# Mine again");
    saveNow(editor);
    await waitFor(() => {
      expect([...win.server.files.values()].map(({ text }) => text)).toEqual([
        "# Theirs",
        "# Mine again",
      ]);
    });
    expect(win.server.creates).toHaveLength(1);
  });

  it.each([
    ["hidden", null],
    ["view only", DOCS.id],
  ])("a_conflict_without_a_folder_keeps_the_text (%s)", async (_, parent) => {
    const win = open(["edit"], parent);
    const editor = await edit(win, "# Mine");
    Object.assign(win.file, { text: "# Theirs", version: 2 });
    win.server.state.fail = (method) =>
      method === "POST"
        ? problem(403, "urn:stube:problem:forbidden")
        : undefined;
    saveNow(editor);
    await win.ui.findByText(
      /Someone else changed Route meanwhile, and you can't add notes to this folder/,
    );
    expect(textOf(editor)).toBe("# Mine");
    expect(win.file.text).toBe("# Theirs");
    expect(win.server.creates).toEqual([]);

    win.server.state.fail = undefined;
    press(win, "Save a copy in my Home");
    // The page shows what the other person wrote.
    await waitFor(() => {
      expect(textOf(win.ui.getByRole("textbox", { name: /^Text of/ }))).toBe(
        "# Theirs",
      );
    });
    expect([...win.server.files.values()].at(-1)).toMatchObject({
      parent: NOTES,
      text: "# Mine",
    });
  });

  it("a_download_has_what_was_typed", async () => {
    const saved = vi.fn();
    vi.spyOn(URL, "createObjectURL").mockImplementation((blob) => {
      void (blob as Blob).text().then(saved);
      return "blob:one";
    });
    const win = open(["edit"]);
    await edit(win, "# Finish");
    press(win, "Download");
    await waitFor(() => {
      expect(saved).toHaveBeenCalledWith("# Finish");
    });
  });

  it("the_save_dialog_of_the_app_comes_after_the_save", async () => {
    const win = open(["edit"]);
    const stored: [string, string | undefined][] = [];
    Object.assign(win.ctx.objects, {
      save: (id: string) => {
        stored.push([id, win.server.files.get(pathId(id))?.text]);
        return Promise.resolve({ saved: false });
      },
    });
    const editor = await edit(win, "# Finish");
    press(win, "Download");
    await waitFor(() => {
      expect(stored).toEqual([[NOTE, "# Finish"]]);
    });

    // After a conflict it is the person's own file, not the one of the other person.
    Object.assign(win.file, { text: "# Theirs", version: 9 });
    write(editor, "# Mine");
    press(win, "Download");
    await waitFor(() => {
      expect(stored).toHaveLength(2);
    });
    expect(stored[1]?.[0]).not.toBe(NOTE);
    expect(stored[1]?.[1]).toBe("# Mine");
  });
});

describe("Sharing from a note's page", () => {
  it("share_opens_the_sharing_panel_for_the_note", async () => {
    const object = encodeURIComponent(NOTE);
    const empty = { items: [], next_cursor: null };
    const win = open(["share"], DOCS.id, {
      "GET /api/v1/household/members": empty,
      [`GET /api/v1/shares?object=${object}&limit=200`]: empty,
      [`GET /api/v1/share-links?object=${object}&limit=200`]: empty,
    });
    fireEvent.click(await win.ui.findByRole("button", { name: "Share" }));
    const dialog = await win.ui.findByRole("dialog", {
      name: "Share Route.MD",
    });
    await waitFor(() => {
      expect(
        dialog.querySelector("section[aria-label=Sharing] [data-ready]"),
      ).toBeTruthy();
    });
    expect(await axeViolations(dialog)).toEqual([]);
    fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(win.ui.queryByRole("dialog")).toBeNull();
    });
  });

  it("without_the_right_to_share_there_is_no_button", async () => {
    const win = open(["edit"]);
    await asked(win);
    expect(win.ui.queryByRole("button", { name: "Share" })).toBeNull();
  });
});
