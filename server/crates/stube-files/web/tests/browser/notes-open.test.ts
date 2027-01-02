import { afterEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { fileId } from "../../test/fixtures.ts";
import {
  BOOK,
  notePath,
  notesServer,
  openNotes,
} from "../../test/notes-server.ts";
// Loaded here, not while a test waits for it.
import "./note-code.ts";

// The box's code arrives late, as over a slow connection.
vi.mock("../../src/notes/OpenNote.svelte", async (original) => {
  await new Promise((done) => setTimeout(done, 1500));
  return await original();
});

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

it("letters_typed_right_after_the_keys_go_to_the_box_and_not_into_the_note", async () => {
  await page.viewport(980, 640);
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
    text: "Beans in May.",
    version: 1,
  });
  const app = openNotes(server, notePath(fileId(10)));
  app.el.style.blockSize = "100dvh";
  cleanup.push(() => app.unmount());
  await userEvent.click(page.getByRole("textbox", { name: "Text of Garden" }));

  await userEvent.keyboard("{Control>}o{/Control}");
  await userEvent.keyboard("gard");

  await expect.element(page.getByRole("combobox")).toHaveValue("gard");
  const note = page.getByRole("textbox", {
    name: "Text of Garden",
    includeHidden: true,
  });
  await expect.element(note).toHaveTextContent("Beans in May.");
  await expect.element(note).not.toHaveTextContent("gard");
});
