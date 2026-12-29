import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { dayOf } from "../src/notes/names.ts";
import { type NotesServer, filled, openNotes } from "./notes-server.ts";
import { parseInPage } from "./parse-in-page.ts";

beforeAll(async () => {
  await parseInPage();
  await import("../src/notes/Notes.svelte");
});
const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  vi.useRealTimers();
});

function open(server: NotesServer) {
  const app = openNotes(server);
  cleanup.push(() => app.unmount());
  return app;
}

const daily = (server: NotesServer) => {
  const folders = [...server.folders].filter(([, { name }]) => name === "Daily");
  return folders.flatMap(([id]) => [...server.files.values()].filter(({ parent }) => parent === id));
};

describe("The note for today", () => {
  it("today_opens_or_starts_one_note", async () => {
    const server = filled();
    const { ui } = open(server);
    await ui.findByRole("tree");
    const today = () => fireEvent.click(ui.getByRole("button", { name: "Today" }));
    today();
    const area = await ui.findByRole("textbox");
    expect(server.folders.size).toBe(1);
    fireEvent.input(area, { target: { value: "Called the roofer" } });
    fireEvent.click(ui.getByRole("button", { name: "Done" }));
    await ui.findByText("Called the roofer");
    const name = `${dayOf(new Date())}.md`;
    expect(daily(server).map((file) => file.name)).toEqual([name]);

    fireEvent.click(await ui.findByText("Garden"));
    await ui.findByText("Beans in May");
    today();
    await ui.findByText("Called the roofer");
    expect(daily(server)).toHaveLength(1);
  });

  it("nothing_written_makes_nothing", async () => {
    const server = filled();
    const { ui } = open(server);
    await ui.findByRole("tree");
    fireEvent.click(ui.getByRole("button", { name: "Today" }));
    await ui.findByRole("textbox");
    fireEvent.click(ui.getByRole("button", { name: "Done" }));
    await waitFor(() => {
      expect(ui.queryByRole("textbox")).toBeNull();
    });
    expect(server.folders.size).toBe(1);
    expect(server.files.size).toBe(3);
  });

  it("a_viewer_is_offered_no_new_one", async () => {
    const server = filled();
    server.books.splice(0, 1, ...server.books.slice(0, 1).map((one) => ({ ...one, can_edit: false })));
    const { ui, calls } = open(server);
    await ui.findByRole("tree");
    fireEvent.click(ui.getByRole("button", { name: "Today" }));
    expect(calls.toast.at(-1)?.message).toBe("There is no note for today yet.");
    expect(ui.queryByRole("textbox")).toBeNull();
  });

  it("the_local_date_counts", () => {
    // The same moment is another day in Greenwich, whichever side of it the test runs on.
    const late = new Date(2026, 11, 31, 23, 59);
    const early = new Date(2027, 0, 1, 0, 1);
    expect([dayOf(late), dayOf(early)]).toEqual(["2026-12-31", "2027-01-01"]);
  });
});
