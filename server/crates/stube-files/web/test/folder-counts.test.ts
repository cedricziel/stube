import { waitFor } from "@testing-library/dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FileNode } from "../src/api.ts";
import { mount } from "./mount.ts";
import {
  HOME,
  HOME_CHANGES,
  NO_CHANGES,
  SETTINGS,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
  placed,
  placedPath,
} from "./fixtures.ts";

const ROOT = node(HOME, "");
const holding = (
  id: number,
  name: string,
  shown: number,
  hidden = 0,
): FileNode =>
  node(folderId(id), name, {
    modified_at: "2026-07-12T10:00:00Z",
    child_count: { shown, hidden },
  });
const MANY = holding(3, "Many", 128, 2);
const ONE = holding(4, "One", 1);
const NONE = holding(5, "None", 0, 3);
// At the cap the server leaves the hidden entries uncounted.
const FULL = { ...holding(6, "Full", 1000), child_count: { shown: 1000 } };
const NEARLY = holding(7, "Nearly", 998, 5);
const UNREAD = node(folderId(8), "Unread", {
  modified_at: "2026-07-12T10:00:00Z",
});
const ALL = [MANY, ONE, NONE, FULL, NEARLY, UNREAD];

const cleanup: (() => unknown)[] = [];
beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2026-08-01T12:00:00Z") });
});
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  vi.useRealTimers();
  Reflect.deleteProperty(HTMLElement.prototype, "clientHeight");
  document.body.replaceChildren();
});

async function open(api: Record<string, unknown> = {}) {
  // jsdom has no layout, and a list draws only what its height holds.
  Object.defineProperty(HTMLElement.prototype, "clientHeight", {
    configurable: true,
    get(this: HTMLElement) {
      return this.closest(".lines") ? 0 : 600;
    },
  });
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/folder/${HOME}`,
    api: { ...SPACES, ...folder(ROOT, ALL), ...api },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  const text = (item: FileNode, part: ".size" | ".under"): string =>
    el.querySelector(`[data-node="${item.id}"] ${part}`)?.textContent.trim() ??
    "no row";
  await waitFor(() => {
    expect(text(ONE, ".size")).not.toBe("no row");
  });
  return { ctx, text };
}

describe("What a folder holds", () => {
  it("is_said_in_the_size_column_without_hidden_entries", async () => {
    const { text } = await open();

    expect(ALL.map((item) => text(item, ".size"))).toEqual([
      "128 items",
      "1 item",
      "Empty",
      "999+ items",
      "998 items",
      "",
    ]);
  });

  it("counts_hidden_entries_for_someone_who_shows_them", async () => {
    const { text } = await open({
      [SETTINGS]: {
        account: { default_view: "list", show_hidden: true, sort: "name" },
      },
    });

    await waitFor(() => {
      expect(text(MANY, ".size")).toBe("130 items");
    });
    expect(text(NONE, ".size")).toBe("3 items");
    expect(text(NEARLY, ".size")).toBe("999+ items");
    expect(text(FULL, ".size")).toBe("999+ items");
  });

  it("follows_the_date_under_the_name", async () => {
    const { text } = await open();

    expect(text(MANY, ".under")).toBe("Jul 12 · 128 items");
    expect(text(UNREAD, ".under")).toBe("Jul 12");
  });

  it("is_read_again_on_the_way_back_up", async () => {
    let shown = 128;
    const { ctx, text } = await open({
      ...folder(MANY, [], [ROOT]),
      [placedPath(HOME)]: (request: Request) =>
        placed(() => [holding(3, "Many", shown), ...ALL.slice(1)])(request),
      // The file that was put into Many.
      [HOME_CHANGES]: () =>
        Response.json({
          ...NO_CHANGES,
          created: shown === 129 ? [fileId(9)] : [],
        }),
    });
    expect(text(MANY, ".size")).toBe("128 items");

    ctx.navigate(`/folder/${MANY.id}`);
    await waitFor(() => {
      expect(text(ONE, ".size")).toBe("no row");
    });
    shown = 129;
    ctx.navigate(`/folder/${HOME}`);

    await waitFor(() => {
      expect(text(MANY, ".size")).toBe("129 items");
    });
  });
});
