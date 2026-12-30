import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "../src/index.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  node,
} from "./fixtures.ts";

const PLACE_LIST = "../src/PlaceList.svelte";
const SHARED = "GET /api/v1/shares?subject=me&limit=200";
const TRASH = "GET /api/files/v1/spaces/sp_family/trash?limit=200";

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  vi.doUnmock(PLACE_LIST);
  document.body.replaceChildren();
});

function open(route: string, api: Record<string, unknown>) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({ route, api: { ...SPACES, ...api } });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx };
}

describe("Loading a place", () => {
  it("offers_try_again_when_the_place_list_fails_to_load_and_recovers", async () => {
    vi.doMock(PLACE_LIST, () => {
      throw new Error("offline");
    });
    const { el } = open("/shared", {
      [SHARED]: { items: [], next_cursor: null },
    });
    const retry = await waitFor(() =>
      within(el).getByRole("button", { name: "Try again" }),
    );
    expect(el.querySelector("[role=alert]")?.textContent).toContain(
      "Files could not be loaded",
    );
    vi.doUnmock(PLACE_LIST);
    fireEvent.click(retry);
    await waitFor(() => {
      expect(within(el).getByText("Nothing is shared with you")).toBeTruthy();
    });
  });

  it("focuses_the_trash_list_when_navigating_from_a_folder", async () => {
    const entry = {
      ...node(fileId(61), "old.pdf"),
      original_path: "Old/",
      trashed_at: "2026-12-01T09:00:00Z",
      trashed_by: null,
      purge_at: "2026-12-31T09:00:00Z",
    };
    const { el, ctx } = open(`/folder/${HOME}`, {
      ...folder(node(HOME, ""), [node(fileId(60), "keep.txt")]),
      [TRASH]: { items: [entry], next_cursor: null },
    });
    const list = await waitFor(() => {
      const found = el.querySelector<HTMLElement>("[role=listbox]");
      if (!found?.textContent.includes("keep.txt"))
        throw new Error("no folder list");
      return found;
    });
    list.focus();
    expect(document.activeElement).toBe(list);
    ctx.navigate("/trash/sp_family");
    await waitFor(() => {
      const trash = el.querySelector<HTMLElement>(
        '[role=listbox][aria-label="Trash"]',
      );
      expect(trash).not.toBeNull();
      expect(document.activeElement).toBe(trash);
    });
  });
});
