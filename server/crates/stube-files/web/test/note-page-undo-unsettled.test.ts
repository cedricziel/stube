import { waitFor } from "@testing-library/dom";
import { afterEach, expect, it, vi } from "vitest";
import { edit, open } from "./note-window.ts";
import { saveNow, write } from "./writing.ts";

afterEach(() => {
  vi.restoreAllMocks();
});

it("files_page_closing_and_unload_wait_for_an_unsettled_undo", async () => {
  const win = open(["edit"]);
  const editor = await edit(win, "# Mine");
  let first = true;
  win.server.state.fail = (method) => {
    if (method === "PUT" && first) {
      first = false;
      return "lost";
    }
    return undefined;
  };
  saveNow(editor);
  await win.ui.findAllByText("Not saved: no connection");
  expect(win.file).toMatchObject({ text: "# Mine", version: 2 });
  write(editor, "# Start");
  const asks = (): boolean => {
    const event = new Event("beforeunload", { cancelable: true });
    window.dispatchEvent(event);
    return event.defaultPrevented;
  };
  const closed: string[] = [];
  const record = win.ctx.calls.window.push.bind(win.ctx.calls.window);
  win.ctx.calls.window.push = (...items: [string, ...unknown[]][]) => {
    if (items.some(([name]) => name === "close")) closed.push(win.file.text);
    return record(...items);
  };
  expect(asks()).toBe(true);
  win.ctx.window.close();
  await waitFor(() => {
    expect(win.ctx.calls.window).toContainEqual(["close"]);
  });
  expect(closed).toEqual(["# Start"]);
  await waitFor(() => {
    expect(win.file).toMatchObject({ text: "# Start", version: 3 });
  });
});
