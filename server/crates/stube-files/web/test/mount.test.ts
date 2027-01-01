import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { mount } from "./mount.ts";
import type { FileNode } from "../src/api.ts";
import {
  HOME,
  SPACES,
  childrenPath,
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

function open(route: string, fixtures: Record<string, unknown> = api) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({ route, api: fixtures });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx, handle };
}

const names = (el: HTMLElement): string[] =>
  [...el.querySelectorAll("[data-node] .name")].map((e) =>
    e.textContent.trim(),
  );

describe("Files bundle", () => {
  it("ancestor_without_availability_is_not_an_unavailable_disk", async () => {
    // `/nodes/{id}/path` returns id, kind and name only; ancestors have no
    // `available` field. That must not read as an unavailable mount.
    const ancestors = [
      { id: HOME, kind: "folder", name: "Home" },
    ] as unknown as readonly FileNode[];
    const a = open(`/folder/${PHOTOS.id}`, {
      ...SPACES,
      ...folder(PHOTOS, [node(fileId(5), "beach.jpg")], ancestors),
    });

    await waitFor(() => {
      expect(names(a.el)).toEqual(["beach.jpg"]);
    });
    expect(a.el.textContent).not.toContain(
      "disk of this folder is unavailable",
    );
  });

  it("two_windows_keep_independent_state", async () => {
    const a = open(`/folder/${PHOTOS.id}`);
    const b = open(`/folder/${DOCS.id}`);
    await waitFor(() => {
      expect(names(a.el)).toEqual(["beach.jpg"]);
      expect(names(b.el)).toEqual(["2024", "taxes.pdf"]);
    });

    await a.handle.unmount();
    const year = [...b.el.querySelectorAll<HTMLElement>("[data-node]")].find(
      (e) => e.querySelector(".name")?.textContent.trim() === "2024",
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
      expect(names(el)).toEqual(["Documents", "Photos"]);
    });
    expect(ctx.calls.window).toContainEqual(["setTitle", "Home"]);
  });

  it("follows_every_page_of_a_folder", async () => {
    const { el } = open(`/folder/${DOCS.id}`, {
      ...api,
      [childrenPath(DOCS.id)]: {
        items: [YEAR],
        next_cursor: "c 1",
        state: "s1",
      },
      [childrenPath(DOCS.id, "&cursor=c+1")]: {
        items: [node(fileId(6), "taxes.pdf")],
        next_cursor: null,
        state: "s1",
      },
    });
    await waitFor(() => {
      expect(names(el)).toEqual(["2024", "taxes.pdf"]);
    });
  });

  it("retries_after_a_failed_load", async () => {
    let calls = 0;
    const { el } = open(`/folder/${PHOTOS.id}`, {
      ...api,
      [childrenPath(PHOTOS.id)]: () => {
        calls += 1;
        return calls === 1
          ? Response.json(
              {
                type: "urn:stube:problem:internal",
                title: "Something went wrong",
                status: 500,
              },
              { status: 500 },
            )
          : Response.json({
              items: [node(fileId(5), "beach.jpg")],
              next_cursor: null,
              state: "s1",
            });
      },
    });
    const retry = await waitFor(() => {
      const button = [...el.querySelectorAll("button")].find(
        (b) => b.textContent.trim() === "Try again",
      );
      if (!button) throw new Error("no retry");
      return button;
    });
    fireEvent.click(retry);
    await waitFor(() => {
      expect(names(el)).toEqual(["beach.jpg"]);
    });
  });

  it("failed_open_shows_a_toast", async () => {
    const el = document.createElement("div");
    document.body.append(el);
    const base = filesContext({ route: `/folder/${PHOTOS.id}`, api });
    const ctx = {
      ...base,
      objects: {
        ...base.objects,
        open: () => Promise.reject(new Error("no viewer")),
      },
    };
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());
    const row = await waitFor(() => {
      const found = el.querySelector<HTMLElement>("[data-node]");
      if (!found) throw new Error("no row");
      return found;
    });
    fireEvent.dblClick(row);
    await waitFor(() => {
      expect(base.calls.toast).toEqual([
        { message: "beach.jpg could not be opened.", opts: { kind: "error" } },
      ]);
    });
  });

  it("refuses_an_incompatible_host", async () => {
    const el = document.createElement("div");
    const ctx = { ...filesContext(), contractVersion: "2.0.0" };
    await expect(Promise.resolve().then(() => mount(el, ctx))).rejects.toThrow(
      "unsupported host",
    );
  });
});
