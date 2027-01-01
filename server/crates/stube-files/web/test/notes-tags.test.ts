import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { axeViolations } from "./axe.ts";
import { fileId } from "./fixtures.ts";
import {
  type NotesServer,
  filled,
  notePath,
  openNotes,
} from "./notes-server.ts";
import { parseInPage } from "./parse-in-page.ts";
import { enter } from "./writing.ts";

const PACKING = fileId(10);
const GARDEN = fileId(11);
beforeAll(parseInPage);
const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

function tagged(): NotesServer {
  const server = filled();
  const garden = server.files.get(GARDEN);
  if (garden) garden.text = "Beans in May #garden";
  server.tags.set("garden", [GARDEN]);
  server.tags.set("may", [GARDEN, PACKING]);
  return server;
}

function open(server: NotesServer, path = "/") {
  const app = openNotes(server, path);
  cleanup.push(() => app.unmount());
  return app;
}

describe("Tags", () => {
  it("a_tag_lists_its_notes", async () => {
    const { ui, el } = open(tagged());
    fireEvent.click(await ui.findByRole("button", { name: "#may, 2 notes" }));
    const list = await ui.findByRole("tree", { name: "Notes with #may" });
    expect(await axeViolations(el)).toEqual([]);
    const names = within(list)
      .getAllByRole("treeitem")
      .map((row) => row.textContent.trim());
    expect(names).toEqual(["Garden", "Packing list"]);
    fireEvent.click(within(list).getByText("Packing list"));
    expect(await ui.findByText("Shoes and a map")).toBeTruthy();
    fireEvent.click(ui.getByRole("button", { name: "Show all notes" }));
    expect(
      await ui.findByRole("tree", { name: "Notes in Notes" }),
    ).toBeTruthy();
  });

  it("a_tag_in_a_note_lists_the_notes_with_it", async () => {
    const { ui } = open(tagged(), notePath(GARDEN));
    enter(await ui.findByRole("textbox"), "#garden");
    fireEvent.click(
      await ui.findByRole("button", { name: "Notes with #garden" }),
    );
    const list = await ui.findByRole("tree", { name: "Notes with #garden" });
    expect(within(list).getAllByRole("treeitem")).toHaveLength(1);
  });

  it("without_tags_there_is_no_list", async () => {
    const server = filled();
    const { ui } = open(server);
    await ui.findByRole("tree", { name: "Notes in Notes" });
    await waitFor(() => {
      expect(server.log.some((line) => line.endsWith("/tags"))).toBe(true);
    });
    expect(ui.queryByText("Tags")).toBeNull();
  });
});
