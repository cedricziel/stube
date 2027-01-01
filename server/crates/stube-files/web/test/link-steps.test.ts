import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "./mount.ts";
import { type FileNode, pathId } from "../src/api.ts";
import {
  childrenPath,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
  nodePath,
} from "./fixtures.ts";

const TRIP = node(folderId(20), "Trip");
const DAY = node(folderId(21), "Day 1");
const text = (n: number, name: string, more: Partial<FileNode> = {}) =>
  node(fileId(n), name, { media_type: "text/plain", size: 9 - n, ...more });
const A = text(1, "a.txt");
const B = text(2, "b.txt");
const C = text(3, "c.txt");

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

const content = (files: readonly FileNode[]): Record<string, unknown> =>
  Object.fromEntries<unknown>(
    files.flatMap((file) => [
      [nodePath(file.id), file],
      [
        `GET /api/files/v1/files/${pathId(file.id)}/content?disposition=inline`,
        () => new Response(`in ${file.name}`),
      ],
    ]),
  );

/** The shared folder in link mode, with `files` in it. */
function open(
  files: readonly FileNode[],
  {
    route = "/",
    api = {},
  }: { route?: string; api?: Record<string, unknown> } = {},
) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route,
    session: { kind: "link" },
    intent: { kind: "open", objects: [{ id: TRIP.id, type: "files/folder" }] },
    save: () => Promise.resolve({ saved: true }),
    api: {
      ...folder(TRIP, files),
      ...folder(DAY, [], [TRIP]),
      ...content(files.filter(({ kind }) => kind === "file")),
      ...api,
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx };
}

const button = (el: HTMLElement, name: string) =>
  el.querySelector<HTMLButtonElement>(`button[aria-label="${name}"]`);
const press = async (el: HTMLElement, name: string) => {
  await waitFor(() => {
    expect(button(el, name)?.disabled).toBe(false);
  });
  const found = button(el, name);
  found?.focus();
  found?.click();
};
const shows = (el: HTMLElement, file: FileNode) =>
  waitFor(() => {
    expect(el.textContent).toContain(`in ${file.name}`);
  });
const pick = async (el: HTMLElement, file: FileNode) => {
  const row = await waitFor(() => {
    const found = el.querySelector(`[data-node="${file.id}"]`);
    if (!found) throw new Error(`no ${file.name}`);
    return found;
  });
  fireEvent.dblClick(row);
  await shows(el, file);
};
const at = (file: FileNode) =>
  `/file/${encodeURIComponent(file.id)}?from=${encodeURIComponent(TRIP.id)}`;

describe("The files of a link one after another", () => {
  it("a_guest_goes_through_the_files_and_back_to_the_list", async () => {
    const { el } = open([DAY, A, B, C]);
    await pick(el, A);

    // The folder before it is none of them.
    await waitFor(() => {
      expect(button(el, "Previous file")?.disabled).toBe(true);
    });
    await press(el, "Next file");
    await shows(el, B);
    await press(el, "Next file");
    await shows(el, C);
    await waitFor(() => {
      expect(button(el, "Next file")?.disabled).toBe(true);
    });
    expect(document.activeElement).toBe(button(el, "Previous file"));
    await press(el, "Previous file");
    await shows(el, B);

    button(el, "Back")?.click();
    await waitFor(() => {
      expect(el.querySelector(`[data-node="${B.id}"]`)).not.toBeNull();
    });
    expect(button(el, "Next file")).toBeNull();
  });

  it("they_come_in_the_order_of_the_list", async () => {
    const { el } = open([A, B, C], {
      api: {
        [childrenPath(TRIP.id).replace("sort=name", "sort=size")]: {
          items: [C, B, A],
          next_cursor: null,
          state: "s1",
        },
      },
    });
    await waitFor(() => {
      expect(el.querySelector("[data-node]")).not.toBeNull();
    });
    const size = [...el.querySelectorAll("button")].find(
      (head) => head.textContent.trim() === "Size",
    );
    if (!size) throw new Error("no Size");
    fireEvent.click(size);
    // C is the smallest.
    await pick(el, C);
    await press(el, "Next file");
    await shows(el, B);
    await press(el, "Next file");
    await shows(el, A);

    // The list is as it was left.
    button(el, "Back")?.click();
    await waitFor(() => {
      expect(
        [...el.querySelectorAll<HTMLElement>("[data-node]")].map(
          (row) => row.dataset["node"],
        ),
      ).toEqual([C.id, B.id, A.id]);
    });
  });

  it("the_arrow_keys_do_it_too_and_leave_a_player_its_own", async () => {
    const { el } = open([A, B], { route: at(A) });
    await shows(el, A);
    await waitFor(() => {
      expect(button(el, "Next file")?.disabled).toBe(false);
    });
    const key = (key: string, target: Element = document.body, more = {}) =>
      fireEvent.keyDown(target, { key, ...more });
    const video = document.createElement("video");
    el.append(video);
    key("ArrowRight", video);
    key("ArrowRight", document.body, { altKey: true });
    expect(el.textContent).toContain(`in ${A.name}`);

    key("ArrowRight");
    await shows(el, B);
    // There is no file after it.
    key("ArrowRight");
    expect(el.textContent).toContain(`in ${B.name}`);
    key("ArrowLeft");
    await shows(el, A);
  });

  it("the_browsers_way_back_leads_to_the_list", async () => {
    const { el, ctx } = open([A, B]);
    await pick(el, A);
    await press(el, "Next file");
    await shows(el, B);
    expect(ctx.calls.navigate.map(({ replace }) => replace)).toEqual([
      false,
      true,
    ]);
  });

  it("a_long_folder_goes_on_after_its_first_page", async () => {
    const { el } = open([A, B, C], {
      api: {
        [childrenPath(TRIP.id)]: {
          items: [A, B],
          next_cursor: "more",
          state: "s1",
        },
        [childrenPath(TRIP.id, "&cursor=more")]: {
          items: [C],
          next_cursor: null,
          state: "s1",
        },
      },
    });
    await pick(el, B);
    await press(el, "Next file");
    await shows(el, C);
  });

  it("a_single_file_has_nothing_before_or_after_it", async () => {
    const { el, ctx } = open([DAY, A], { route: at(A) });
    await shows(el, A);
    await waitFor(() => {
      expect(ctx.calls.api.some((call) => call.includes("/children"))).toBe(
        true,
      );
    });
    expect(button(el, "Next file")).toBeNull();
  });

  it("a_file_that_is_shared_alone_has_no_way_to_others", async () => {
    const el = document.createElement("div");
    document.body.append(el);
    const ctx = filesContext({
      session: { kind: "link" },
      intent: { kind: "open", objects: [{ id: A.id, type: "files/file" }] },
      api: content([A, B]),
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());
    await shows(el, A);
    expect(button(el, "Next file")).toBeNull();
    expect(ctx.calls.api.some((call) => call.includes("/folders/"))).toBe(
      false,
    );
  });
});
