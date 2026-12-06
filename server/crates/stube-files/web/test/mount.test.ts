import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { mount } from "../src/index.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
} from "./fixtures.ts";

const PHOTOS = node(folderId(2), "Photos");
const DOCS = node(folderId(3), "Documents");
const YEAR = node(folderId(4), "2024");
const api = {
  ...SPACES,
  ...folder(node(HOME, ""), [PHOTOS, DOCS]),
  ...folder(PHOTOS, [node(fileId(5), "beach.jpg")]),
  ...folder(DOCS, [YEAR, node(fileId(6), "taxes.pdf")]),
  ...folder(YEAR, [node(fileId(7), "receipt.pdf")]),
};

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

function open(route: string) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({ route, api });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx, handle };
}

const names = (el: HTMLElement): string[] =>
  [...el.querySelectorAll("[data-node]")].map((e) => e.textContent.trim());

describe("Files bundle", () => {
  it("two_windows_keep_independent_state", async () => {
    const a = open(`/folder/${PHOTOS.id}`);
    const b = open(`/folder/${DOCS.id}`);
    await waitFor(() => {
      expect(names(a.el)).toEqual(["beach.jpg"]);
      expect(names(b.el)).toEqual(["2024", "taxes.pdf"]);
    });

    await a.handle.unmount();
    const year = [...b.el.querySelectorAll<HTMLElement>("[data-node]")].find(
      (e) => e.textContent.trim() === "2024",
    );
    if (!year) throw new Error("no 2024 row");
    fireEvent.dblClick(year);
    await waitFor(() => {
      expect(names(b.el)).toEqual(["receipt.pdf"]);
    });
    expect(b.ctx.calls.navigate).toEqual([
      { path: `/folder/${YEAR.id}`, replace: false },
    ]);
    expect(a.ctx.calls.navigate).toEqual([]);
  });

  it("root_route_shows_home", async () => {
    const { el, ctx } = open("/");
    await waitFor(() => {
      expect(names(el)).toEqual(["Photos", "Documents"]);
    });
    expect(ctx.calls.window).toContainEqual(["setTitle", "Home"]);
  });

  it("refuses_an_incompatible_host", async () => {
    const el = document.createElement("div");
    const ctx = { ...filesContext(), contractVersion: "2.0.0" };
    await expect(Promise.resolve().then(() => mount(el, ctx))).rejects.toThrow(
      "unsupported host",
    );
  });
});
