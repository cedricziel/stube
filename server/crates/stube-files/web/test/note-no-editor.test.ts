import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, beforeAll, expect, it, vi } from "vitest";
import { fileId } from "./fixtures.ts";
import { open } from "./note-window.ts";
import { filled, notePath, openNotes } from "./notes-server.ts";
import { parseInPage } from "./parse-in-page.ts";

vi.mock("../src/write/Writer.svelte", () => {
  throw new Error("offline");
});
beforeAll(parseInPage);
let close: () => unknown;
afterEach(() => close());

it("without_the_editor_the_note_can_still_be_read", async () => {
  const server = filled();
  const garden = server.files.get(fileId(11));
  if (garden) garden.text = "Beans in **May**";
  const { ui, el, unmount } = openNotes(server, notePath(fileId(11)));
  close = unmount;
  expect((await ui.findByRole("alert")).textContent).toContain(
    "The editor could not be loaded",
  );
  expect(await ui.findByText("May")).toBeTruthy();
  expect(el.querySelector("strong")?.textContent).toBe("May");
  expect(ui.queryByRole("textbox")).toBeNull();
  expect(ui.queryByRole("button", { name: "Save note" })).toBeNull();
});

it("without_the_editor_a_file_can_still_be_read_and_ticked", async () => {
  vi.spyOn(console, "error").mockImplementation(() => undefined);
  const win = open(["edit"]);
  win.file.text = "- [ ] Milk";
  close = () => undefined;
  fireEvent.click(await win.ui.findByRole("checkbox", { name: "Milk" }));
  await waitFor(
    () => {
      expect(win.file.text).toBe("- [x] Milk");
    },
    { timeout: 4000 },
  );
  expect(win.ui.queryByRole("textbox")).toBeNull();
});
