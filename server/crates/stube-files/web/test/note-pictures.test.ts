import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { Tree } from "../src/notes/tree.ts";
import { axeViolations } from "./axe.ts";
import { fileId, folderId } from "./fixtures.ts";
import { BOOK, filled, notePath, openNotes } from "./notes-server.ts";
import { parseInPage } from "./parse-in-page.ts";

const GARDEN = fileId(11);
const TRIPS = folderId(2);
const MAP = fileId(20);
beforeAll(parseInPage);
const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

function open(text: string) {
  const server = filled();
  // A person who may only read sees the formatted note.
  server.books.splice(
    0,
    1,
    ...server.books.map((one) => ({ ...one, can_edit: false })),
  );
  server.files.set(MAP, {
    name: "Map of 2026.png",
    parent: TRIPS,
    text: "",
    version: 1,
  });
  const garden = server.files.get(GARDEN);
  if (garden) garden.text = text;
  const app = openNotes(server, notePath(GARDEN));
  cleanup.push(() => app.unmount());
  return { ...app, server };
}

const srcOf = (el: HTMLElement) =>
  [...el.querySelectorAll("img")].map((img) => img.getAttribute("src"));
const HERE = `https://stube.test/api/files/v1/files/${MAP.split(":").at(-1) ?? ""}/content?disposition=inline`;

describe("Pictures in a note", () => {
  it("a_picture_is_shown_when_in_view", async () => {
    const { ui, el } = open(
      "![[map of 2026.png]] ![[Map of 2026.png|300]] ![The map](Trips/Map%20of%202026.png)",
    );
    const picture = await ui.findByRole("img", { name: "The map" });
    expect(srcOf(el)).toEqual([HERE, HERE, HERE]);
    // The browser asks for a lazy picture when it comes near the part in view.
    expect(picture.getAttribute("loading")).toBe("lazy");
    expect(el.querySelectorAll("img")[1]?.getAttribute("width")).toBe("300");
    expect(await axeViolations(el)).toEqual([]);
  });

  it("hidden_and_missing_look_the_same", async () => {
    // A picture that the person may not see is not in the list, so it is the same as none.
    const { ui, el, server } = open(
      "See ![[Secret.png]] and ![Plan](../Plan.png)",
    );
    await waitFor(() => {
      expect(server.log.some((line) => line.includes("show=pictures"))).toBe(
        true,
      );
    });
    expect((await ui.findByText(/^See/)).textContent.trim()).toBe(
      "See Secret.png and Plan",
    );
    expect(srcOf(el)).toEqual([]);
  });

  it("a_broken_picture_is_its_name", async () => {
    const { ui, el } = open("![[Map of 2026.png]]");
    fireEvent.error(await ui.findByRole("img"));
    expect(await ui.findByText("Map of 2026.png")).toBeTruthy();
    expect(srcOf(el)).toEqual([]);
  });

  it("nothing_is_loaded_from_the_internet", async () => {
    const { ui, el, server } = open(
      "![Far](https://example.org/a.png) ![Near](//example.org/a.png)",
    );
    expect(await ui.findByRole("link", { name: /Far/ })).toBeTruthy();
    expect(srcOf(el)).toEqual([]);
    expect(server.log.every((line) => !line.includes("example.org"))).toBe(
      true,
    );
  });

  it("an_address_starts_at_the_folder_of_the_note", () => {
    const entry = (
      id: string,
      parent: string,
      name: string,
      kind: "folder" | "file",
    ) => ({
      id,
      parent,
      name,
      kind,
      modified_at: "",
    });
    const tree = new Tree(BOOK, [
      entry(TRIPS, BOOK, "Trips", "folder"),
      entry(MAP, TRIPS, "Map.png", "file"),
      entry(GARDEN, BOOK, "Bed.png", "file"),
    ]);
    const at = (path: string, from: string) => tree.at(path, from)?.id;
    expect(at("Map.png", TRIPS)).toBe(MAP);
    expect(at("./../trips/map.png", TRIPS)).toBe(MAP);
    expect(at("../Bed.png", TRIPS)).toBe(GARDEN);
    expect(at("../../Bed.png", TRIPS)).toBeUndefined();
    expect(at("Trips", BOOK)).toBeUndefined();
  });
});
