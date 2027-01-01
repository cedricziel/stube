import type { CollectionEvent } from "@stube/sdk";
import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { pathId } from "../src/api.ts";
import { collectionOf } from "../src/live.ts";
import { mount } from "./mount.ts";
import { axeViolations } from "./axe.ts";
import {
  FAMILY,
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

const ROOT = node(HOME, "");
const DOCS = node(folderId(3), "Docs");
const ARCHIVE = node(folderId(4), "Archive");
const TRIP = node(folderId(5), "Trip");
const OLD = node(folderId(6), "Old");
const A = node(fileId(31), "a.pdf");
const B = node(fileId(32), "b.pdf");
const CHANGES = `GET /api/files/v1/spaces/sp_home/changes?since=s1&max_changes=500`;

interface Sent {
  readonly id: string;
  readonly parent: unknown;
  readonly key: string | null;
}

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

/**
 * A Files window on Docs holding a.pdf, b.pdf, Archive and Trip. `answer` replies to each move;
 * `denied` lists the permissions the caller lacks, as `permission object`.
 */
function open(
  options: {
    answer?: (sent: Sent) => Response | Promise<Response> | undefined;
    home?: () => Promise<Response>;
    family?: () => Response | Promise<Response>;
    denied?: readonly string[];
    archive?: typeof ARCHIVE;
    /** The folders in Docs; the list shows three rows in jsdom, so keep folders and files few. */
    folders?: readonly (typeof ARCHIVE)[];
    files?: () => readonly (typeof A)[];
    /** What the space reports as gone since the window listed it. */
    destroyed?: () => readonly string[];
  } = {},
) {
  const el = document.createElement("div");
  document.body.append(el);
  const sent: Sent[] = [];
  const checked: string[] = [];
  const move = async (request: Request): Promise<Response> => {
    const url = new URL(request.url);
    const body = (await request.json()) as { parent?: unknown };
    const entry: Sent = {
      id: decodeURIComponent(url.pathname).split("/").at(-1) ?? "",
      parent: body.parent,
      key: request.headers.get("Idempotency-Key"),
    };
    sent.push(entry);
    return options.answer?.(entry) ?? Response.json({}, { status: 200 });
  };
  const archive = options.archive ?? ARCHIVE;
  const routes: Record<string, unknown> = {
    ...SPACES,
    ...folder(ROOT, [DOCS]),
    [nodePath(HOME)]: options.home ?? ROOT,
    "GET /api/v1/ui/manifest": { modules: [] },
    [nodePath(FAMILY)]: options.family ?? node(FAMILY, "Family"),
    ...folder(DOCS, [], [ROOT]),
    [childrenPath(DOCS.id)]: () =>
      Response.json({
        items: [
          ...(options.folders ?? [archive]),
          ...(options.files?.() ?? [A, B]),
        ],
        next_cursor: null,
        state: "s1",
      }),
    ...folder(archive, [OLD], [ROOT, DOCS]),
    ...folder(OLD, [], [ROOT, DOCS, archive]),
    ...folder(TRIP, [], [ROOT, DOCS]),
    [CHANGES]: () =>
      Response.json({
        created: [],
        updated: [],
        destroyed: options.destroyed?.() ?? [],
        new_state: "s1",
        has_more: false,
      }),
    "POST /api/v1/authz/check": async (request: Request) => {
      const { permission, object } = (await request.json()) as {
        permission: string;
        object: string;
      };
      checked.push(`${permission} ${object}`);
      return Response.json({
        allowed: !options.denied?.includes(`${permission} ${object}`),
      });
    },
  };
  for (const n of [A, B, TRIP, ARCHIVE])
    routes[`PATCH /api/files/v1/nodes/${pathId(n.id)}`] = move;
  const base = filesContext({ route: `/folder/${DOCS.id}`, api: routes });
  const listeners = new Set<(event: CollectionEvent) => void>();
  const ctx = {
    ...base,
    events: {
      subscribe: (
        _collections: readonly string[],
        callback: (event: CollectionEvent) => void,
      ) => {
        listeners.add(callback);
        return () => {
          listeners.delete(callback);
        };
      },
    },
  };
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return {
    el,
    ctx: base,
    sent,
    checked,
    /** Tells the window its space changed to state `s2`. */
    changed: () => {
      for (const callback of listeners)
        callback({
          kind: "changed",
          changed: {
            [collectionOf(HOME)]: {
              "stube:core:household:00000000-0000-7000-8000-000000000002": "s2",
            },
          },
        });
    },
  };
}

const rowOf = (el: HTMLElement, id: string): Promise<HTMLElement> =>
  waitFor(() => {
    const found = el
      .querySelector(`[data-node="${id}"]`)
      ?.closest<HTMLElement>("[role=option]");
    if (!found)
      throw new Error(
        `no row for ${id}: ${[...el.querySelectorAll("[data-node]")].map((e) => e.textContent).join("|")}`,
      );
    return found;
  });

/** Selects `ids` the way a keyboard or mouse does: the first by click, the rest with Ctrl. */
async function select(el: HTMLElement, ...ids: string[]): Promise<void> {
  for (const [at, id] of ids.entries())
    fireEvent.click(await rowOf(el, id), { ctrlKey: at > 0 });
}

const dialog = (): HTMLDialogElement => {
  const found = document.querySelector<HTMLDialogElement>("dialog[open]");
  if (!found) throw new Error("no dialog is open");
  return found;
};
const buttonIn = (root: ParentNode, name: string): HTMLButtonElement => {
  const found = [...root.querySelectorAll("button")].find(
    (b) =>
      b.getAttribute("aria-label") === name || b.textContent.trim() === name,
  );
  if (!found) throw new Error(`no button ${name}`);
  return found;
};
const openMove = (el: HTMLElement) => {
  fireEvent.click(buttonIn(el, "Move to…"));
  return waitFor(dialog);
};
/** The destination's row in the dialog, which opens that folder. */
const folderRow = (name: string) =>
  waitFor(() => {
    const found = [
      ...dialog().querySelectorAll<HTMLButtonElement>("[data-dest]"),
    ].find((b) => b.textContent.trim() === name);
    if (!found)
      throw new Error(`no destination ${name}: ${dialog().textContent}`);
    return found;
  });
const status = () =>
  dialog().querySelector("[role=status]")?.textContent.trim();

describe("Files Move to…", () => {
  async function spaces(el: HTMLElement) {
    await select(el, A.id);
    await openMove(el);
    await folderRow("Archive");
    fireEvent.click(buttonIn(dialog(), "Up"));
    await folderRow("Docs");
    fireEvent.click(buttonIn(dialog(), "Up"));
    return folderRow("Family");
  }

  it("move_to_shows_a_denied_space", async () => {
    const win = open({
      family: () =>
        problem(403, "urn:stube:problem:forbidden", "Access denied"),
    });
    fireEvent.click(await spaces(win.el));
    await waitFor(() => {
      expect(dialog().textContent).toContain("Access denied");
    });
    expect(buttonIn(dialog(), "Move here").disabled).toBe(true);
    fireEvent.click(await folderRow("Home"));
    await folderRow("Docs");
    expect(dialog().textContent).not.toContain("Access denied");
    expect(win.sent).toHaveLength(0);
  });

  it("move_to_uses_the_last_space_chosen", async () => {
    let finish!: (response: Response) => void;
    const pending = new Promise<Response>((resolve) => {
      finish = resolve;
    });
    const family = vi.fn(() => pending);
    let finishHome!: (response: Response) => void;
    const home = vi.fn(
      () =>
        new Promise<Response>((resolve) => {
          finishHome = resolve;
        }),
    );
    const win = open({ family, home });
    fireEvent.click(await spaces(win.el));
    await waitFor(() => {
      expect(family).toHaveBeenCalledOnce();
    });
    fireEvent.click(await folderRow("Home"));
    await waitFor(() => {
      expect(home).toHaveBeenCalledOnce();
    });
    finish(Response.json(node(FAMILY, "Family")));
    await new Promise((resolve) => setTimeout(resolve, 0));
    finishHome(Response.json(ROOT));
    expect(status()).not.toContain("Family");
    await folderRow("Docs");
    expect(status()).toContain("Home");
    expect(win.sent).toHaveLength(0);
  });

  it("move_to_keeps_destination_during_request", async () => {
    let finish!: (response: Response) => void;
    const pending = new Promise<Response>((resolve) => {
      finish = resolve;
    });
    const win = open({ answer: () => pending });
    await select(win.el, A.id);
    const sheet = await openMove(win.el);
    fireEvent.click(await folderRow("Archive"));
    const old = await folderRow("Old");
    fireEvent.click(buttonIn(sheet, "Move here"));
    await waitFor(() => {
      expect(win.sent).toHaveLength(1);
    });
    try {
      expect(buttonIn(sheet, "Up").disabled).toBe(true);
      expect(old.disabled).toBe(true);
      expect(win.sent[0]?.parent).toBe(ARCHIVE.id);
    } finally {
      finish(Response.json({}));
    }
    await waitFor(() => {
      expect(document.querySelector("dialog[open]")).toBeNull();
    });
    expect(win.ctx.calls.toast.at(-1)?.message).toBe("a.pdf moved to Archive.");
  });

  it("move_to_moves_selection_into_chosen_folder", async () => {
    const win = open();
    // Nothing selected: nothing to move.
    await rowOf(win.el, A.id);
    expect(win.el.querySelector('[aria-label="Move to…"]')).toBeNull();

    await select(win.el, A.id, B.id);
    const sheet = await openMove(win.el);
    // It says what moves and from where, and where it would go.
    expect(sheet.textContent).toContain("2 items");
    expect(sheet.textContent).toContain("Docs");
    expect(await axeViolations(sheet)).toEqual([]);
    // Moving to the folder the items are in is refused.
    expect(buttonIn(sheet, "Move here").disabled).toBe(true);

    fireEvent.click(await folderRow("Archive"));
    await waitFor(() => {
      expect(status()).toContain("Archive");
    });
    await folderRow("Old");
    const here = buttonIn(dialog(), "Move here");
    await waitFor(() => {
      expect(here.disabled).toBe(false);
    });
    fireEvent.click(here);

    await waitFor(() => {
      expect(win.sent.map((s) => [s.id, s.parent])).toEqual([
        [pathId(A.id), ARCHIVE.id],
        [pathId(B.id), ARCHIVE.id],
      ]);
    });
    expect(new Set(win.sent.map((s) => s.key)).size).toBe(2);
    expect(win.sent.every((s) => s.key?.startsWith('"'))).toBe(true);
    await waitFor(() => {
      expect(document.querySelector("dialog[open]")).toBeNull();
    });
    expect(win.el.querySelector(`[data-node="${A.id}"]`)).toBeNull();
    expect(win.el.querySelector(`[data-node="${B.id}"]`)).toBeNull();
    expect(win.el.querySelector('[aria-label="Move to…"]')).toBeNull();
    expect(win.ctx.calls.toast.at(-1)?.message).toBe(
      "2 items moved to Archive.",
    );
    // The permission the server will check was asked first.
    expect(win.checked).toContain(`delete ${A.id}`);
    expect(win.checked).toContain(`edit ${ARCHIVE.id}`);
  });

  it("move_to_cancel_moves_nothing_and_keeps_the_selection", async () => {
    const win = open();
    await select(win.el, A.id);
    await openMove(win.el);
    fireEvent.click(await folderRow("Archive"));
    fireEvent.click(buttonIn(dialog(), "Cancel"));
    await waitFor(() => {
      expect(document.querySelector("dialog[open]")).toBeNull();
    });
    expect(win.sent).toEqual([]);
    expect((await rowOf(win.el, A.id)).getAttribute("aria-selected")).toBe(
      "true",
    );
    // Back on the toolbar, ready for another try.
    expect(buttonIn(win.el, "Move to…")).toBeTruthy();
  });

  it("move_to_refuses_invalid_destinations", async () => {
    const external = { ...ARCHIVE, origin: "external" as const };
    const win = open({
      archive: external,
      folders: [external, TRIP],
      files: () => [],
    });
    // A folder is not moved into itself, and its row cannot be opened as the destination.
    await select(win.el, TRIP.id);
    await openMove(win.el);
    const trip = await folderRow("Trip");
    expect(trip.disabled).toBe(true);

    // An external disk is read-only here.
    fireEvent.click(await folderRow("Archive"));
    await waitFor(() => {
      expect(status()).toMatch(/external disk/);
    });
    expect(buttonIn(dialog(), "Move here").disabled).toBe(true);

    // The folder the items are in refuses too.
    fireEvent.click(buttonIn(dialog(), "Up"));
    await waitFor(() => {
      expect(status()).toMatch(/already in/);
    });
    expect(buttonIn(dialog(), "Move here").disabled).toBe(true);
    expect(win.sent).toEqual([]);
  });

  it("move_to_retry_sends_the_same_keys_for_unmoved_items", async () => {
    let failB = true;
    const win = open({
      answer: (sent) => {
        if (sent.id === pathId(B.id) && failB) throw new TypeError("offline");
        return undefined;
      },
    });
    await select(win.el, A.id, B.id);
    await openMove(win.el);
    fireEvent.click(await folderRow("Archive"));
    await folderRow("Old");
    fireEvent.click(buttonIn(dialog(), "Move here"));

    // a.pdf moved; b.pdf did not, and the dialog says so and offers another try.
    await waitFor(() => {
      expect(dialog().querySelector("[role=alert]")?.textContent).toContain(
        "b.pdf could not be moved",
      );
    });
    expect(win.el.querySelector(`[data-node="${A.id}"]`)).toBeNull();
    expect((await rowOf(win.el, B.id)).getAttribute("aria-selected")).toBe(
      "true",
    );
    const firstKey = win.sent.find((s) => s.id === pathId(B.id))?.key;
    expect(firstKey).toBeTruthy();

    failB = false;
    fireEvent.click(buttonIn(dialog(), "Try again"));
    await waitFor(() => {
      expect(document.querySelector("dialog[open]")).toBeNull();
    });
    // a.pdf was not sent again; b.pdf repeated with its first key.
    expect(win.sent.map((s) => s.id)).toEqual([
      pathId(A.id),
      pathId(B.id),
      pathId(B.id),
    ]);
    expect(win.sent[2]?.key).toBe(firstKey);
    expect(win.el.querySelector(`[data-node="${B.id}"]`)).toBeNull();
  });

  it("move_to_another_destination_starts_with_new_keys", async () => {
    let fail = true;
    const win = open({
      folders: [ARCHIVE, TRIP],
      files: () => [A],
      answer: () =>
        fail
          ? problem(500, "urn:stube:problem:internal", "Try later")
          : undefined,
    });
    await select(win.el, A.id);
    await openMove(win.el);
    fireEvent.click(await folderRow("Archive"));
    await folderRow("Old");
    fireEvent.click(buttonIn(dialog(), "Move here"));
    await waitFor(() => {
      expect(dialog().querySelector("[role=alert]")).not.toBeNull();
    });

    // Choosing elsewhere is a different move.
    fail = false;
    fireEvent.click(buttonIn(dialog(), "Up"));
    fireEvent.click(await folderRow("Trip"));
    await waitFor(() => {
      expect(buttonIn(dialog(), "Move here").disabled).toBe(false);
    });
    fireEvent.click(buttonIn(dialog(), "Move here"));
    await waitFor(() => {
      expect(win.sent).toHaveLength(2);
    });
    expect(win.sent[1]?.parent).toBe(TRIP.id);
    expect(win.sent[1]?.key).not.toBe(win.sent[0]?.key);
  });

  it("move_to_denied_keeps_item_selected_and_in_place", async () => {
    const win = open({
      answer: () =>
        problem(
          403,
          "urn:stube:problem:forbidden",
          "You can't change this folder",
        ),
    });
    await select(win.el, A.id);
    await openMove(win.el);
    fireEvent.click(await folderRow("Archive"));
    await folderRow("Old");
    fireEvent.click(buttonIn(dialog(), "Move here"));
    await waitFor(() => {
      expect(dialog().querySelector("[role=alert]")?.textContent).toContain(
        "You can't change this folder",
      );
    });
    expect((await rowOf(win.el, A.id)).getAttribute("aria-selected")).toBe(
      "true",
    );
    // Another destination or Cancel remain.
    expect(buttonIn(dialog(), "Cancel")).toBeTruthy();
  });

  it("move_to_read_only_item_cannot_move", async () => {
    const win = open({ denied: [`delete ${A.id}`] });
    await select(win.el, A.id);
    await openMove(win.el);
    fireEvent.click(await folderRow("Archive"));
    await folderRow("Old");
    await waitFor(() => {
      expect(status()).toMatch(/permission/);
    });
    expect(buttonIn(dialog(), "Move here").disabled).toBe(true);
    expect(win.sent).toEqual([]);
  });

  it("move_to_drops_items_that_left_the_folder", async () => {
    let gone = false;
    const win = open({
      files: () => (gone ? [B] : [A, B]),
      destroyed: () => (gone ? [A.id] : []),
    });
    await select(win.el, A.id, B.id);
    await openMove(win.el);
    expect(dialog().textContent).toContain("2 items");

    // a.pdf is trashed elsewhere while the dialog is up.
    gone = true;
    win.changed();
    await waitFor(() => {
      expect(dialog().textContent).toContain("b.pdf");
    });
    fireEvent.click(await folderRow("Archive"));
    await folderRow("Old");
    fireEvent.click(buttonIn(dialog(), "Move here"));
    await waitFor(() => {
      expect(win.sent.map((s) => s.id)).toEqual([pathId(B.id)]);
    });
  });

  it("move_to_closes_when_the_folder_changes", async () => {
    const win = open();
    await select(win.el, A.id);
    await openMove(win.el);
    win.ctx.navigate(`/folder/${ARCHIVE.id}`);
    await waitFor(() => {
      expect(document.querySelector("dialog[open]")).toBeNull();
    });
    expect(win.sent).toEqual([]);
  });

  it("move_to_is_in_the_phone_action_sheet", async () => {
    const win = open();
    // The action sheet of a long press offers it beside Rename and Move to trash.
    const row = (await rowOf(win.el, A.id)).querySelector<HTMLElement>(
      `[data-node="${A.id}"]`,
    );
    if (!row) throw new Error("no row");
    vi.useFakeTimers();
    fireEvent.pointerDown(row, {
      pointerType: "touch",
      clientX: 10,
      clientY: 10,
    });
    vi.advanceTimersByTime(600);
    vi.useRealTimers();
    const sheet = await waitFor(dialog);
    fireEvent.click(buttonIn(sheet, "Move to…"));
    await waitFor(() => {
      expect(dialog().textContent).toContain("a.pdf");
      expect(buttonIn(dialog(), "Move here")).toBeTruthy();
    });
  });
});
