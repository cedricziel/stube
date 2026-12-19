import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { mount } from "../src/index.ts";
import { pathId } from "../src/api.ts";
import { axeViolations } from "./axe.ts";
import {
  HOME,
  SPACES,
  childrenPath,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
  nodePath,
  problem,
} from "./fixtures.ts";

const DOCS = node(folderId(3), "Docs");
const A = node(fileId(31), "alpha.txt", { media_type: "text/plain" });
const INVOICE = node(fileId(32), "invoice.pdf");
const ZETA = node(fileId(33), "zeta.txt");
const SONG = node(fileId(34), "song.mp3", { media_type: "audio/mpeg" });
const FILES = [A, INVOICE, SONG, ZETA];
const content = (file: { id: string }): string =>
  `GET /api/files/v1/files/${pathId(file.id)}/content?disposition=inline`;
const text = (body: string) => () =>
  new Response(body, { headers: { "content-type": "text/plain" } });

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

function open(api: Record<string, unknown> = {}) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/folder/${DOCS.id}`,
    api: {
      ...SPACES,
      ...folder(DOCS, FILES, [node(HOME, "")]),
      ...Object.fromEntries(FILES.map((file) => [nodePath(file.id), file])),
      ...api,
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx };
}

/** The item list, once its rows are there. */
const listOf = (el: HTMLElement): Promise<HTMLElement> =>
  waitFor(() => {
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list?.querySelector("[data-node]")) throw new Error("no rows yet");
    return list;
  });

/** The id of the node the list's active row shows. */
function activeNode(list: HTMLElement): string | undefined {
  const id = list.getAttribute("aria-activedescendant");
  const row = id ? document.getElementById(id) : null;
  return row?.querySelector<HTMLElement>("[data-node]")?.dataset["node"];
}

describe("Files keyboard", () => {
  it("f2_renames_and_keeps_focus", async () => {
    let body: unknown = null;
    let renamed = false;
    const { el } = open({
      [`PATCH /api/files/v1/nodes/${pathId(INVOICE.id)}`]: async (
        request: Request,
      ) => {
        body = await request.json();
        renamed = true;
        return Response.json({ ...INVOICE, name: "bill.pdf" });
      },
      [childrenPath(DOCS.id)]: () =>
        Response.json({
          items: [
            A,
            renamed ? { ...INVOICE, name: "bill.pdf" } : INVOICE,
            ZETA,
          ],
          next_cursor: null,
          state: renamed ? "s2" : "s1",
        }),
    });
    const list = await listOf(el);
    list.focus();
    fireEvent.keyDown(list, { key: "ArrowDown" });
    expect(activeNode(list)).toBe(INVOICE.id);

    fireEvent.keyDown(list, { key: "F2" });
    const dialog = await waitFor(() => {
      const found = el.querySelector<HTMLElement>("dialog[open]");
      if (!found) throw new Error("no rename dialog");
      return found;
    });
    const input = dialog.querySelector("input");
    if (!input) throw new Error("no name field");
    expect(input.value).toBe("invoice.pdf");
    fireEvent.input(input, { target: { value: "bill.pdf" } });
    const form = dialog.querySelector("form");
    if (!form) throw new Error("no form");
    fireEvent.submit(form);

    await waitFor(() => {
      expect(dialog.hasAttribute("open")).toBe(false);
    });
    expect(body).toEqual({ name: "bill.pdf" });
    await waitFor(() => {
      expect(el.textContent).toContain("bill.pdf");
    });
    expect(document.activeElement).toBe(list);
    expect(activeNode(list)).toBe(INVOICE.id);
  });

  it("type_ahead_focuses_match", async () => {
    const { el } = open();
    const list = await listOf(el);
    list.focus();
    for (const key of "inv") fireEvent.keyDown(list, { key });
    expect(activeNode(list)).toBe(INVOICE.id);
  });

  it("f6_cycles_regions", async () => {
    const { el } = open();
    const list = await listOf(el);
    list.focus();
    const region = (): string | undefined =>
      (document.activeElement as HTMLElement | null)
        ?.closest("[aria-label]")
        ?.getAttribute("aria-label") ?? undefined;
    const f6 = (shiftKey = false): void => {
      fireEvent.keyDown(document.activeElement ?? el, { key: "F6", shiftKey });
    };

    // Details are closed, so the cycle is sidebar, breadcrumbs, items.
    f6();
    expect(region()).toBe("Places");
    f6();
    expect(region()).toBe("Breadcrumb");
    f6();
    expect(document.activeElement).toBe(list);
    f6(true);
    expect(region()).toBe("Breadcrumb");
  });

  it("delete_trashes_the_selection_and_escape_clears_it", async () => {
    const trashed: string[] = [];
    const trash = (request: Request) => {
      trashed.push(decodeURIComponent(new URL(request.url).pathname));
      return Promise.resolve(new Response(null, { status: 204 }));
    };
    const { el, ctx } = open({
      [`DELETE /api/files/v1/nodes/${pathId(A.id)}`]: trash,
      [`DELETE /api/files/v1/nodes/${pathId(ZETA.id)}`]: trash,
    });
    const list = await listOf(el);
    list.focus();
    // Select alpha.txt and zeta.txt, then Escape clears and Delete has nothing to do.
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    fireEvent.keyDown(list, { key: "Escape" });
    expect(el.querySelectorAll("[aria-selected=true]")).toHaveLength(0);
    fireEvent.keyDown(list, { key: "End" });
    fireEvent.keyDown(list, { key: "Home", ctrlKey: true });
    fireEvent.keyDown(list, { key: " " });
    fireEvent.keyDown(list, { key: "Delete" });
    await waitFor(() => {
      expect(trashed.sort()).toEqual(
        [A.id, ZETA.id].map((id) => `/api/files/v1/nodes/${pathId(id)}`).sort(),
      );
    });
    await waitFor(() => {
      expect(el.querySelector(`[data-node="${A.id}"]`)).toBeNull();
    });
    expect(el.querySelector(`[data-node="${INVOICE.id}"]`)).not.toBeNull();
    expect(ctx.calls.toast.at(-1)?.message).toBe("2 items moved to the trash.");
  });

  /** The open preview over the window, if any. */
  const previewOf = (el: HTMLElement): HTMLElement | null =>
    el.querySelector<HTMLElement>("section.preview");
  // jsdom does not reflect `inert` to an attribute; Chromium's real inertness is proven in the host page.
  const inert = (el: HTMLElement): boolean | undefined =>
    (el.querySelector(".layout") as { inert?: boolean } | null)?.inert;
  const selectedCount = (el: HTMLElement): number =>
    el.querySelectorAll("[aria-selected=true]").length;

  it("space_toggles_preview", async () => {
    const { el, ctx } = open({ [content(A)]: text("Milk, eggs") });
    const list = await listOf(el);
    list.focus();
    fireEvent.keyDown(list, { key: "Home" });
    expect(activeNode(list)).toBe(A.id);
    expect(selectedCount(el)).toBe(1);

    fireEvent.keyDown(list, { key: " " });
    const preview = await waitFor(() => {
      const found = previewOf(el);
      if (!found) throw new Error("no preview");
      return found;
    });
    expect(preview.getAttribute("aria-label")).toBe("Preview of alpha.txt");
    await waitFor(() => {
      expect(preview.querySelector("pre")?.textContent).toBe("Milk, eggs");
    });
    // The folder stays mounted, but nothing in it is reachable while the preview covers it.
    expect(inert(el)).toBe(true);
    expect(el.contains(list)).toBe(true);
    expect(document.activeElement).toBe(preview);

    fireEvent.keyDown(document.activeElement ?? preview, { key: " " });
    await waitFor(() => {
      expect(previewOf(el)).toBeNull();
    });
    expect(inert(el)).toBe(false);
    await waitFor(() => {
      expect(document.activeElement).toBe(list);
    });
    expect(activeNode(list)).toBe(A.id);
    expect(selectedCount(el)).toBe(1);
    expect(ctx.calls.window.at(-1)).toEqual(["setTitle", "Docs"]);
  });

  it("space_keeps_selecting_unselected_items_and_with_modifiers", async () => {
    const { el } = open();
    const list = await listOf(el);
    list.focus();
    fireEvent.keyDown(list, { key: "Home" });
    fireEvent.keyDown(list, { key: "ArrowDown", ctrlKey: true });
    expect(activeNode(list)).toBe(INVOICE.id);
    fireEvent.keyDown(list, { key: " " });
    expect(selectedCount(el)).toBe(2);
    fireEvent.keyDown(list, { key: " ", ctrlKey: true });
    fireEvent.keyDown(list, { key: " ", metaKey: true });
    fireEvent.keyDown(list, { key: " ", shiftKey: true });
    expect(selectedCount(el)).toBe(1);
    expect(previewOf(el)).toBeNull();
  });

  it("space_in_the_preview_leaves_controls_to_themselves", async () => {
    const { el } = open({ [content(A)]: text("Milk, eggs") });
    const list = await listOf(el);
    list.focus();
    fireEvent.keyDown(list, { key: "Home" });
    fireEvent.keyDown(list, { key: " " });
    const preview = await waitFor(() => {
      const found = previewOf(el);
      if (!found) throw new Error("no preview");
      return found;
    });
    const download = await waitFor(() => {
      const button = [...preview.querySelectorAll("button")].find(
        (b) => b.textContent.trim() === "Download",
      );
      if (!button) throw new Error("no download button");
      return button;
    });
    fireEvent.keyDown(download, { key: " " });
    expect(previewOf(el)).toBe(preview);
    // Escape closes from the same place.
    fireEvent.keyDown(download, { key: "Escape" });
    await waitFor(() => {
      expect(previewOf(el)).toBeNull();
    });
  });

  it("space_on_media_controls_does_not_close_the_preview", async () => {
    const { el } = open();
    const list = await listOf(el);
    list.focus();
    fireEvent.keyDown(list, { key: "End" });
    fireEvent.keyDown(list, { key: "ArrowUp" });
    expect(activeNode(list)).toBe(SONG.id);
    fireEvent.keyDown(list, { key: " " });
    const audio = await waitFor(() => {
      const found = previewOf(el)?.querySelector("audio");
      if (!found) throw new Error("no audio player");
      return found;
    });
    fireEvent.keyDown(audio, { key: " " });
    expect(previewOf(el)).not.toBeNull();
    fireEvent.keyDown(audio, { key: "Escape" });
    await waitFor(() => {
      expect(previewOf(el)).toBeNull();
    });
  });

  it("denied_preview_shows_the_problem_and_space_still_closes", async () => {
    const { el } = open({
      [nodePath(A.id)]: () =>
        problem(403, "urn:stube:problem:forbidden", "You can't open this file"),
    });
    const list = await listOf(el);
    list.focus();
    fireEvent.keyDown(list, { key: "Home" });
    fireEvent.keyDown(list, { key: " " });
    const preview = await waitFor(() => {
      const found = previewOf(el);
      if (!found?.textContent.includes("You can't open this file"))
        throw new Error("no problem shown");
      return found;
    });
    expect(preview.querySelector("pre")).toBeNull();
    fireEvent.keyDown(preview, { key: " " });
    await waitFor(() => {
      expect(previewOf(el)).toBeNull();
    });
    expect(selectedCount(el)).toBe(1);
  });

  it("window_has_no_axe_violations", async () => {
    const { el } = open();
    await listOf(el);
    expect(await axeViolations(el)).toEqual([]);
  });
});
