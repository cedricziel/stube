import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "../src/index.ts";
import { pathId } from "../src/api.ts";
import { iconOf } from "../src/format.ts";
import {
  childrenPath,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
  problem,
} from "./fixtures.ts";

const TRIP = node(folderId(1), "Trip");
const DAY = node(folderId(2), "Day 1", { parent: TRIP.id });
const BEACH = node(fileId(3), "beach.jpg", { media_type: "image/jpeg" });
const UNSURE =
  "Some files may not be in the ZIP. The ZIP lists what was left out.";

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

function open(api: Record<string, unknown>, root = TRIP) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    session: { kind: "link" },
    intent: {
      kind: "open",
      objects: [{ id: root.id, type: `files/${root.kind}` }],
    },
    api,
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx };
}

const row = (el: HTMLElement, id: string) =>
  el.querySelector(`[data-node="${id}"]`);
const button = (el: HTMLElement, name: string) => {
  const found = [...el.querySelectorAll("button")].find(
    (b) => (b.getAttribute("aria-label") ?? b.textContent.trim()) === name,
  );
  if (!found) throw new Error(`no ${name}`);
  return found;
};

describe("ZIP notice on a shared folder", () => {
  it("is cautious where the search stops at its limit", async () => {
    const many = Array.from({ length: 51 }, (_, i) =>
      node(folderId(100 + i), `Box ${String(i)}`),
    );
    const api = Object.assign(
      folder(TRIP, many),
      ...many.map((box) => folder(box, [])),
    ) as Record<string, unknown>;
    const { el } = open(api);
    await waitFor(() => {
      expect(el.textContent).toContain(UNSURE);
    });
  });

  it("is cautious where a folder cannot be listed", async () => {
    vi.spyOn(console, "error").mockReturnValue();
    const { el } = open({
      ...folder(TRIP, [DAY]),
      [childrenPath(DAY.id)]: () => problem(500, "about:blank"),
    });
    await waitFor(() => {
      expect(el.textContent).toContain(UNSURE);
    });
  });

  it("says so once the download starts before the check is done", async () => {
    let answer: (response: Response) => void = () => undefined;
    const { el } = open({
      ...folder(TRIP, [DAY]),
      [childrenPath(DAY.id)]: () =>
        new Promise<Response>((resolve) => {
          answer = resolve;
        }),
      [`GET /api/files/v1/folders/${pathId(TRIP.id)}/archive`]: () =>
        new Response("PK"),
    });
    await waitFor(() => {
      expect(row(el, DAY.id)).not.toBeNull();
    });
    expect(el.textContent).not.toContain(UNSURE);
    vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:zip");
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockReturnValue();
    const download = button(el, "Download folder");
    expect(download.disabled).toBe(false);
    fireEvent.click(download);
    await waitFor(() => {
      expect(el.textContent).toContain(UNSURE);
    });
    answer(Response.json({ items: [], next_cursor: null, state: "s1" }));
    await waitFor(() => {
      expect(el.textContent).not.toContain(UNSURE);
    });
  });
});

describe("Back", () => {
  it("returns focus to the file that was opened", async () => {
    const { el, ctx } = open({
      ...folder(TRIP, [DAY, BEACH]),
      ...folder(DAY, []),
      ...folder(BEACH, []),
    });
    await waitFor(() => {
      expect(row(el, BEACH.id)).not.toBeNull();
    });
    ctx.navigate(`/file/${BEACH.id}?from=${TRIP.id}`);
    await waitFor(() => {
      button(el, "Back");
    });
    button(el, "Back").click();
    await waitFor(() => {
      const list = el.querySelector("[role=listbox]");
      expect(document.activeElement).toBe(list);
      const active = list?.getAttribute("aria-activedescendant") ?? "";
      expect(
        document.getElementById(active)?.querySelector("[data-node]"),
      ).toBe(row(el, BEACH.id));
    });
  });

  it("returns focus to the folder that was left", async () => {
    const second = node(folderId(4), "Day 2", { parent: TRIP.id });
    const { el, ctx } = open({
      ...folder(TRIP, [DAY, second]),
      ...folder(DAY, []),
      ...folder(second, [], [TRIP]),
    });
    await waitFor(() => {
      expect(row(el, second.id)).not.toBeNull();
    });
    ctx.navigate(`/folder/${second.id}`);
    await waitFor(() => {
      expect(el.textContent).toContain("Nothing has been shared");
    });
    ctx.navigate(`/folder/${TRIP.id}`);
    await waitFor(() => {
      const list = el.querySelector("[role=listbox]");
      expect(document.activeElement).toBe(list);
      const active = list?.getAttribute("aria-activedescendant") ?? "";
      expect(
        document.getElementById(active)?.querySelector("[data-node]"),
      ).toBe(row(el, second.id));
    });
  });
});

describe("icons", () => {
  it.each([
    ["Letter.pdf", "application/pdf", "file-pdf"],
    ["Shopping.txt", "text/plain", "file-text"],
    ["Directions.md", "text/markdown", "file-text"],
    ["Beach.jpg", "image/jpeg", "photos"],
    ["song.mp3", "audio/mpeg", "music"],
    ["speech.mp4", "video/mp4", "video"],
    ["Old papers.zip", "application/zip", "archive"],
    ["Budget.ods", "application/vnd.oasis.opendocument.spreadsheet", "file"],
    ["unknown", null, "file"],
  ])("tells what %s is", (name, media_type, icon) => {
    expect(iconOf(node(fileId(5), name, { media_type }))).toBe(icon);
  });
});
