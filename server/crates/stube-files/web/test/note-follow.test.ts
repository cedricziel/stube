import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { pathId } from "../src/api.ts";
import { mount } from "../src/index.ts";
import { parseNote } from "../src/note-tree.ts";
import { SPACES, fileId, filesContext, folderId, node, nodePath, pathPath, problem } from "./fixtures.ts";

const NOTE = fileId(80);
const PLAN = fileId(81);
const TICKETS = fileId(82);
const BOOK = folderId(80);
const TRIPS = folderId(81);
const cleanup: (() => unknown)[] = [];
beforeEach(() => {
  // jsdom has no workers.
  vi.stubGlobal(
    "Worker",
    class {
      onmessage?: (event: MessageEvent) => void;
      postMessage(text: string): void {
        queueMicrotask(() => this.onmessage?.(new MessageEvent("message", { data: parseNote(text) })));
      }
      terminate(): void {
        return;
      }
    },
  );
});
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  vi.unstubAllGlobals();
  document.body.replaceChildren();
});

const entry = (id: string, name: string, parent: string, kind = "file") => ({
  id,
  name,
  parent,
  kind,
  modified_at: "2026-12-01T10:00:00Z",
});

/** The page of the note Trips/Start.md, which links to a plan and to a note that is not there. */
async function open(books: readonly string[] | "guest", seen: readonly string[] = [BOOK, TRIPS]) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/file/${NOTE}`,
    api: {
      ...SPACES,
      [nodePath(NOTE)]: node(NOTE, "Start.md", { parent: TRIPS }),
      // The folders above that the person may see, and the note.
      [pathPath(NOTE)]: {
        items: [...seen.map((id) => ({ id, name: "", kind: "folder" })), { id: NOTE, name: "Start.md", kind: "file" }],
      },
      [`GET /api/files/v1/files/${pathId(NOTE)}/content?disposition=inline`]: () =>
        new Response("[[Plan]], [[Tickets]] and [[Hidden]]", { headers: { etag: '"1"' } }),
      "POST /api/v1/authz/check": { allowed: false },
      "GET /api/files/v1/notebooks": () =>
        books === "guest"
          ? problem(403, "urn:stube:problem:forbidden", "Forbidden")
          : Response.json({
              items: books.map((id) => ({ id, name: "Notes", own: true, shared: false, can_edit: true })),
            }),
      [`GET /api/files/v1/notebooks/${pathId(BOOK)}/notes`]: {
        items: [
          entry(TRIPS, "Trips", BOOK, "folder"),
          entry(NOTE, "Start.md", TRIPS),
          entry(PLAN, "Plan.md", BOOK),
        ],
        next_cursor: null,
      },
      [`GET /api/files/v1/folders/${pathId(TRIPS)}/children?sort=name&order=asc&limit=200`]: {
        items: [node(NOTE, "Start.md", { parent: TRIPS }), node(TICKETS, "Tickets.md", { parent: TRIPS })],
        next_cursor: null,
        state: "1",
      },
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  const link = await within(el).findByRole("link", { name: "Plan" });
  return { link, el, calls: ctx.calls };
}

describe("A link in a note, in Files", () => {
  it("files_viewer_follows_a_link", async () => {
    const { link, calls } = await open([BOOK]);
    fireEvent.click(link);
    await waitFor(() => {
      expect(calls.navigate.at(-1)?.path).toBe(`/file/${PLAN}`);
    });
  });

  it("outside_a_notebook_only_the_folder_counts", async () => {
    const { link, el, calls } = await open([]);
    fireEvent.click(link);
    await waitFor(() => {
      expect(calls.toast.at(-1)?.message).toBe("There is no note called Plan here.");
    });
    fireEvent.click(within(el).getByRole("link", { name: "Hidden" }));
    await waitFor(() => {
      expect(calls.toast.at(-1)?.message).toBe("There is no note called Hidden here.");
    });
    expect(calls.navigate).toEqual([]);
  });

  it.each([
    ["a_member_with_only_the_folder", [folderId(99)]],
    ["a_guest_with_a_share_link", "guest"],
  ] as const)("%s_follows_links_inside_it", async (_, books) => {
    // Nothing above Trips is theirs to see.
    const { link, el, calls } = await open(books, [TRIPS]);
    fireEvent.click(link);
    await waitFor(() => {
      expect(calls.toast.at(-1)?.message).toBe("There is no note called Plan here.");
    });
    fireEvent.click(within(el).getByRole("link", { name: "Tickets" }));
    await waitFor(() => {
      expect(calls.navigate.at(-1)?.path).toBe(`/file/${TICKETS}`);
    });
    expect(calls.toast).toHaveLength(1);
    // The names are asked for, so a long folder is not read.
    const listed = calls.api.filter((call) => call.includes(`${pathId(TRIPS)}/children`));
    expect(listed).toHaveLength(4);
    expect(listed.every((call) => /&name=(?:Plan|Tickets)\.(?:md|markdown)&/.test(call))).toBe(true);
  });

  it("a_note_shared_alone_leads_nowhere", async () => {
    const { link, calls } = await open("guest", []);
    fireEvent.click(link);
    await waitFor(() => {
      expect(calls.toast.at(-1)?.message).toBe("There is no note called Plan here.");
    });
    expect(calls.navigate).toEqual([]);
  });
});
