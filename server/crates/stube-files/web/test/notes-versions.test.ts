import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { axeViolations } from "./axe.ts";
import { fileId, problem } from "./fixtures.ts";
import { type NotesServer, filled, notePath, openNotes } from "./notes-server.ts";
import { parseInPage } from "./parse-in-page.ts";
import { textOf, write } from "./writing.ts";

const GARDEN = fileId(11);
beforeAll(parseInPage);
const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

/** Garden, saved twice before. */
function saved(): NotesServer {
  const server = filled();
  const garden = server.files.get(GARDEN);
  if (garden) garden.version = 3;
  server.earlier.set(GARDEN, [
    { text: "Beans in April", version: 2 },
    { text: "Beans", version: 1 },
  ]);
  return server;
}
function open(server: NotesServer) {
  const app = openNotes(server, notePath(GARDEN));
  cleanup.push(() => app.unmount());
  const { ui } = app;
  const page = () => ui.findByRole("textbox", { name: "Text of Garden" });
  const press = async (): Promise<void> => {
    fireEvent.click(await ui.findByRole("menuitem", { name: "Versions", hidden: true }));
  };
  /** Restores the version saved on that day of December. */
  const restore = async (day: number): Promise<void> => {
    const list = await ui.findByRole("list", { name: "Versions" });
    const row = within(list).getByRole("button", { name: new RegExp(`^Restore: Saved Dec ${String(day)}\\b`) });
    fireEvent.click(row);
    const asked = await ui.findByRole("dialog", { name: "Restore this version?" });
    fireEvent.click(within(asked).getByRole("button", { name: "Restore" }));
  };
  return { ...app, page, press, restore };
}

describe("Versions in Notes", () => {
  it("an_earlier_text_comes_back_to_the_page", async () => {
    const server = saved();
    const { ui, el, page, press, restore } = open(server);
    expect(textOf(await page())).toBe("Beans in May");
    await press();
    await ui.findByRole("list", { name: "Versions" });
    expect(await axeViolations(el)).toEqual([]);
    await restore(1);
    await ui.findByText("Version restored.");
    fireEvent.click(ui.getByRole("button", { name: "Close" }));
    await waitFor(async () => {
      expect(textOf(await page())).toBe("Beans");
    });
    expect(server.earlier.get(GARDEN)?.[0]?.text).toBe("Beans in May");
  });

  it("text_typed_last_is_a_version_too", async () => {
    const server = saved();
    const { ui, page, press, restore } = open(server);
    write(await page(), "Beans in May, peas in June");
    await press();
    await restore(1);
    await ui.findByText("Version restored.");
    expect(server.earlier.get(GARDEN)?.[0]?.text).toBe("Beans in May, peas in June");
    await waitFor(async () => {
      expect(textOf(await page())).toBe("Beans");
    });
  });

  it("text_that_cannot_be_saved_keeps_the_list_closed", async () => {
    const server = saved();
    server.fail = (method, path) =>
      method === "PUT" && path.endsWith("/content")
        ? problem(403, "urn:stube:problem:forbidden", "Not allowed")
        : undefined;
    const { ui, page, press } = open(server);
    write(await page(), "Peas");
    await press();
    await ui.findByRole("button", { name: "Save note" });
    expect(ui.queryByRole("dialog", { name: "Versions" })).toBeNull();
    expect(textOf(await page())).toBe("Peas");
  });

  it("a_change_made_meanwhile_is_kept", async () => {
    const server = saved();
    const { ui, press, restore } = open(server);
    await press();
    await ui.findByRole("list", { name: "Versions" });
    const garden = server.files.get(GARDEN);
    if (garden) Object.assign(garden, { text: "Roses", version: 4 });
    await restore(1);
    await ui.findByText("The file changed. Refresh history before restoring.");
    expect(server.files.get(GARDEN)?.text).toBe("Roses");
  });

  it("without_access_to_the_history_it_says_so", async () => {
    const server = saved();
    server.history = false;
    const { ui, press } = open(server);
    await press();
    await ui.findByText("There are no versions of this note that you can see.");
    expect(ui.queryByRole("list", { name: "Versions" })).toBeNull();
  });
});
