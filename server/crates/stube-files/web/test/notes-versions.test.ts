import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { axeViolations } from "./axe.ts";
import { fileId, problem } from "./fixtures.ts";
import {
  type NotesServer,
  filled,
  notePath,
  openNotes,
} from "./notes-server.ts";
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
    fireEvent.click(
      await ui.findByRole("menuitem", { name: "Versions", hidden: true }),
    );
  };
  /** Opens the version saved on that day of December. */
  const show = async (day: number): Promise<HTMLElement> => {
    const list = await ui.findByRole("list", { name: "Versions" });
    const row = within(list).getByRole("button", {
      name: new RegExp(`^Show: Saved Dec ${String(day)}\\b`),
    });
    fireEvent.click(row);
    return ui.findByRole("dialog", {
      name: new RegExp(`^Saved Dec ${String(day)}\\b`),
    });
  };
  const restore = async (day: number): Promise<void> => {
    const asked = await show(day);
    fireEvent.click(within(asked).getByRole("button", { name: "Restore" }));
  };
  return { ...app, page, press, show, restore };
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
    expect(server.earlier.get(GARDEN)?.[0]?.text).toBe(
      "Beans in May, peas in June",
    );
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

  it("a_version_is_read_before_it_comes_back", async () => {
    const server = saved();
    server.earlier
      .get(GARDEN)
      ?.splice(1, 1, { text: "# April\n\nSow **beans** early", version: 1 });
    const { press, show } = open(server);
    await press();
    const asked = await show(1);
    const text = await within(asked).findByRole("region", {
      name: "Text of this version",
    });
    expect(within(text).getByRole("heading", { name: "April" })).toBeTruthy();
    expect(text.querySelector("strong")?.textContent).toBe("beans");
    expect(await axeViolations(asked)).toEqual([]);
    // Reading changes nothing.
    fireEvent.click(within(asked).getByRole("button", { name: "Back" }));
    expect(server.files.get(GARDEN)?.version).toBe(3);
  });

  it.each([
    [null, "This version can't be shown here. You can still restore it."],
    ["", "This version is empty."],
  ])("a_version_without_a_text_says_so: %s", async (text, words) => {
    const server = saved();
    server.fail = (_, path) =>
      path.endsWith("/text") ? Response.json({ version: 1, text }) : undefined;
    const { press, show } = open(server);
    await press();
    await within(await show(1)).findByText(words);
  });

  it("a_version_that_cannot_be_shown_comes_back", async () => {
    const server = saved();
    server.fail = (_, path) =>
      path.endsWith("/text")
        ? Response.json({ version: 1, text: null })
        : undefined;
    const { ui, press, show } = open(server);
    await press();
    const asked = await show(1);
    await within(asked).findByText(/^This version can't be shown here/);
    fireEvent.click(within(asked).getByRole("button", { name: "Restore" }));
    await ui.findByText("Version restored.");
    expect(server.files.get(GARDEN)?.text).toBe("Beans");
  });

  it("an_old_text_is_only_to_read", async () => {
    const server = saved();
    server.earlier.get(GARDEN)?.splice(1, 1, {
      text: [
        "- [ ] Dig",
        "[[Packing list]] and [the list](Trips/Packing%20list.md), #garden",
        "![Beds](https://pictures.example/beds.png) ![Plan](plan.png) ![[map.png]]",
        "[Seeds](https://seeds.example) <img src=x onerror=alert(1)>",
      ].join("\n\n"),
      version: 1,
    });
    const { press, show, calls } = open(server);
    await press();
    const text = await within(await show(1)).findByRole("region", {
      name: "Text of this version",
    });
    expect(
      text.querySelector(
        "img, input, button, iframe, [role=link], [role=checkbox]",
      ),
    ).toBeNull();
    expect(within(text).getByRole("img", { name: "Not done" })).toBeTruthy();
    // What leads to the web does so in a tab of its own, and only when it is selected.
    for (const link of text.querySelectorAll("a"))
      expect(link.target).toBe("_blank");
    expect([...text.querySelectorAll("a")].map((a) => a.textContent)).toEqual([
      "Beds (pictures.example)",
      "Seeds (seeds.example)",
    ]);
    // A picture that is not drawn here says its name, so that nobody takes it for missing.
    expect(
      [...text.querySelectorAll(".named")].map((one) => one.textContent.trim()),
    ).toEqual(["plan.png", "map.png"]);
    server.log.length = 0;
    const steps = calls.navigate.length;
    for (const word of ["Dig", "Packing list", "the list", "#garden"])
      fireEvent.click(within(text).getAllByText(new RegExp(word))[0] ?? text);
    expect(server.log).toEqual([]);
    expect(calls.navigate).toHaveLength(steps);
    expect(server.files.get(GARDEN)?.version).toBe(3);
  });

  it("a_text_that_does_not_load_can_be_tried_again", async () => {
    const server = saved();
    server.fail = (_, path) =>
      path.endsWith("/text")
        ? problem(503, "about:blank", "Unavailable")
        : undefined;
    const { press, show } = open(server);
    await press();
    const asked = await show(1);
    await within(asked).findByText("Could not load this version.");
    server.fail = undefined;
    fireEvent.click(within(asked).getByRole("button", { name: "Try again" }));
    await within(asked).findByRole("region", { name: "Text of this version" });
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
