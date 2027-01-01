import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { mount } from "./mount.ts";
import {
  HOME,
  SPACES,
  childrenPath,
  filesContext,
  folder,
  folderId,
  node,
} from "./fixtures.ts";

const DOCS = node(folderId(3), "Docs");

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

/** An empty folder that the server says the person may or may not edit. */
function open(mayEdit: boolean, docs = DOCS): HTMLElement {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/folder/${DOCS.id}`,
    api: {
      ...SPACES,
      ...folder(docs, [], [node(HOME, "")]),
      [childrenPath(DOCS.id)]: () =>
        Response.json({ items: [], next_cursor: null, state: "s1" }),
      "POST /api/v1/authz/check": { allowed: mayEdit },
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return el;
}

const buttons = (el: HTMLElement): string[] =>
  [...el.querySelectorAll(".bar button")].map((b) => b.textContent.trim());

describe("an empty folder", () => {
  it("offers a viewer nothing that adds to it", async () => {
    const el = open(false);

    await waitFor(() => {
      expect(el.textContent).toContain("This folder is empty");
      expect(buttons(el)).not.toContain("New folder");
    });
    expect(buttons(el)).not.toContain("Upload");
    expect(el.textContent).not.toContain("Files you add here");
  });

  it("offers an editor New folder and Upload", async () => {
    const el = open(true);

    await waitFor(() => {
      expect(el.textContent).toContain("Files you add here");
      expect(buttons(el)).toContain("New folder");
    });
    expect(buttons(el)).toContain("Upload");
  });

  it.each([
    [
      "a folder on a disk of the server",
      true,
      { ...DOCS, origin: "external" as const },
    ],
    ["a folder that may only be viewed", false, DOCS],
  ])("lists no offline note in %s", async (_, mayEdit, docs) => {
    const el = open(mayEdit, docs);
    await waitFor(() => {
      expect(el.textContent).toContain("This folder is empty");
      expect(buttons(el)).not.toContain("New folder");
    });

    const more = [...el.querySelectorAll<HTMLElement>(".bar button")].find(
      (b) => b.textContent.trim() === "More",
    );
    if (!more) throw new Error("no More");
    fireEvent.click(more);
    await waitFor(() => {
      expect(el.textContent).toContain("Private bills");
    });
    expect(el.textContent).not.toContain("Edit offline note");
  });
});
