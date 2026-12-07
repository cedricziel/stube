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
} from "./fixtures.ts";

const DOCS = node(folderId(3), "Docs");
const A = node(fileId(31), "alpha.txt");
const INVOICE = node(fileId(32), "invoice.pdf");
const ZETA = node(fileId(33), "zeta.txt");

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
      ...folder(DOCS, [A, INVOICE, ZETA], [node(HOME, "")]),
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

  it("window_has_no_axe_violations", async () => {
    const { el } = open();
    await listOf(el);
    expect(await axeViolations(el)).toEqual([]);
  });
});
