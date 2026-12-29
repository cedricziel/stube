import type {
  DragAndDrop,
  DropEffect,
  ObjectPayload,
  ObjectRef,
} from "@stube/sdk";
import { waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { mount } from "../src/index.ts";
import { pathId } from "../src/api.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  longFolder,
  node,
  placedPath,
  problem,
} from "./fixtures.ts";

const DOCS = node(folderId(3), "Docs");
const PHOTOS = node(folderId(4), "Photos");
const TRIP = node(folderId(5), "Trip");
const FILES = [
  node(fileId(31), "a.pdf"),
  node(fileId(32), "b.pdf"),
  node(fileId(33), "c.pdf"),
];

interface Target {
  readonly el: HTMLElement;
  readonly label: string;
  readonly accept: readonly string[];
  onDrop(payload: ObjectPayload, effect: DropEffect): void;
}
interface Source {
  readonly el: HTMLElement;
  readonly label: string;
  readonly effects: readonly DropEffect[] | undefined;
  payload(): readonly ObjectRef[];
}

/** A `ctx.dnd` that keeps what the window registers, so a test can drag and drop by hand. */
function recordingDnd() {
  const sources: Source[] = [];
  const targets: Target[] = [];
  const dnd: DragAndDrop = {
    pointerDrag: true,
    draggable: (el, payload, opts) => {
      const source = { el, label: opts.label, effects: opts.effects, payload };
      sources.push(source);
      return () => sources.splice(sources.indexOf(source), 1);
    },
    dropTarget: (el, opts) => {
      const target = { el, ...opts };
      targets.push(target);
      return () => targets.splice(targets.indexOf(target), 1);
    },
    offer: () => undefined,
  };
  return { dnd, sources, targets };
}

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

/** The drop target labelled `label`, inside `within` when given, once the window registered it. */
const targetOf = (
  win: { targets: readonly Target[] },
  label: string,
  within = "",
): Promise<Target> =>
  waitFor(() => {
    const found = win.targets.find(
      (t) => t.label === label && (!within || t.el.closest(within)),
    );
    if (!found) throw new Error(`no drop target ${label}`);
    return found;
  });

const payloadOf = (...items: ObjectRef[]): ObjectPayload => ({
  v: 1,
  items,
  source: { module: "files", window: "w1" },
});

/** A Files window on `shown`; `PATCH` and `POST` on nodes are answered and recorded. */
function open(
  shown: typeof DOCS,
  children: readonly (typeof DOCS)[],
  ancestors: readonly (typeof DOCS)[] = [node(HOME, "")],
  api: Record<string, unknown> = {},
) {
  const el = document.createElement("div");
  document.body.append(el);
  const sent: { key: string; body: unknown }[] = [];
  const answer = async (request: Request) => {
    const url = new URL(request.url);
    sent.push({
      key: `${request.method} ${decodeURIComponent(url.pathname)}`,
      body: await request.json(),
    });
    return Response.json({}, { status: 200 });
  };
  const routes: Record<string, unknown> = {
    ...SPACES,
    ...folder(shown, children, ancestors),
    ...api,
  };
  for (const n of [...FILES, TRIP, DOCS]) {
    routes[`PATCH /api/files/v1/nodes/${pathId(n.id)}`] = answer;
    routes[`POST /api/files/v1/nodes/${pathId(n.id)}/copy`] =
      answer;
  }
  const recorded = recordingDnd();
  const ctx = {
    ...filesContext({ route: `/folder/${shown.id}`, api: routes }),
  };
  const handle = mount(el, { ...ctx, dnd: recorded.dnd });
  cleanup.push(() => handle.unmount());
  return { el, ctx, sent, ...recorded };
}

const rowOf = (el: HTMLElement, id: string): HTMLElement => {
  const found = el
    .querySelector(`[data-node="${id}"]`)
    ?.closest<HTMLElement>("[role=option]");
  if (!found) throw new Error(`no row for ${id}`);
  return found;
};

describe("Files drag and drop", () => {
  it("drag_between_windows_moves_files", async () => {
    const from = open(DOCS, FILES);
    const to = open(PHOTOS, []);
    await waitFor(() => rowOf(from.el, fileId(31)));

    // Select all three files, then drag one of them: the drag carries the selection.
    for (const f of FILES)
      rowOf(from.el, f.id).dispatchEvent(
        new MouseEvent("click", { bubbles: true, ctrlKey: true }),
      );
    const source = from.sources.find(
      (s) => s.el === rowOf(from.el, fileId(32)),
    );
    if (!source) throw new Error("the row is not draggable");
    const items = source.payload();
    expect(items.map((i) => [i.id, i.type, i.title])).toEqual(
      FILES.map((f) => [f.id, "files/file", f.name]),
    );

    // The other window's folder area takes it.
    const target = await waitFor(() => {
      const found = to.targets.find((t) => t.label === "Photos");
      if (!found) throw new Error("no drop target for the shown folder");
      return found;
    });
    expect(target.accept).toEqual(["files/file", "files/folder"]);
    target.onDrop(
      { v: 1, items, source: { module: "files", window: "w1" } },
      "move",
    );
    await waitFor(() => {
      expect(to.sent).toEqual(
        FILES.map((f) => ({
          key: `PATCH /api/files/v1/nodes/${pathId(f.id)}`,
          body: { parent: PHOTOS.id },
        })),
      );
    });
  });

  it("ctrl_drop_of_files_id_from_other_module_copies", async () => {
    const win = open(DOCS, [TRIP]);
    // A folder row is a drop target of its own.
    const target = await waitFor(() => {
      const found = win.targets.find((t) => t.label === "Trip");
      if (!found) throw new Error("no drop target for the Trip row");
      return found;
    });
    target.onDrop(
      {
        v: 1,
        items: [
          // Photos' asset and the file behind it; only the file is Files' to copy.
          {
            id: "stube:photos:asset:0190aa00-0000-7000-8000-000000000099",
            type: "photos/asset",
          },
          { id: fileId(33), type: "files/file", title: "c.pdf" },
        ],
        source: { module: "photos", window: "w2" },
      },
      "copy",
    );
    await waitFor(() => {
      expect(win.sent).toEqual([
        {
          key: `POST /api/files/v1/nodes/${pathId(fileId(33))}/copy`,
          body: { parent: TRIP.id, on_conflict: "rename" },
        },
      ]);
    });
  });

  it("drop_onto_breadcrumb_and_sidebar_moves_there", async () => {
    const win = open(TRIP, FILES);
    await waitFor(() => rowOf(win.el, fileId(31)));
    const labels = win.targets.map((t) => t.label);
    // The shown folder, the Home crumb and the spaces in the sidebar.
    expect(labels).toEqual(expect.arrayContaining(["Trip", "Home", "Family"]));
    const family = win.targets.find(
      (t) => t.label === "Family" && t.el.closest("nav[aria-label=Places]"),
    );
    if (!family) throw new Error("no sidebar target");
    family.onDrop(payloadOf({ id: fileId(31), type: "files/file" }), "move");
    const home = await targetOf(win, "Home", "nav[aria-label=Breadcrumb]");
    home.onDrop(payloadOf({ id: fileId(32), type: "files/file" }), "move");
    await waitFor(() => {
      expect(win.sent).toEqual([
        {
          key: `PATCH /api/files/v1/nodes/${pathId(fileId(31))}`,
          body: { parent: folderId(90) },
        },
        {
          key: `PATCH /api/files/v1/nodes/${pathId(fileId(32))}`,
          body: { parent: HOME },
        },
      ]);
    });
  });

  it("drop_back_into_its_own_folder_moves_nothing", async () => {
    const win = open(DOCS, FILES);
    await waitFor(() => rowOf(win.el, fileId(31)));
    const here = await targetOf(win, "Docs", ".content");
    // a.pdf is already in Docs; the Trip folder is not.
    here.onDrop(
      payloadOf(
        { id: fileId(31), type: "files/file" },
        { id: TRIP.id, type: "files/folder" },
      ),
      "move",
    );
    await waitFor(() => {
      expect(win.sent.map((s) => s.key)).toEqual([
        `PATCH /api/files/v1/nodes/${pathId(TRIP.id)}`,
      ]);
    });
  });

  it.each([
    ["moves_only_what_is_not_there_yet", false],
    ["moves_nothing_when_that_cannot_be_checked", true],
  ] as const)("drop_into_a_long_folder_%s", async (_, broken) => {
    // c.pdf is the last of 301 rows, and one page is loaded.
    const [, , last] = FILES as [typeof DOCS, typeof DOCS, typeof DOCS];
    const rows = Array.from({ length: 300 }, (_, i) =>
      node(fileId(1000 + i), `a-${String(i).padStart(3, "0")}`),
    );
    const win = open(DOCS, [], [node(HOME, "")], {
      ...longFolder(DOCS, () => [...rows, last], [node(HOME, "")]),
      ...(broken && {
        [placedPath(DOCS.id)]: () =>
          problem(503, "about:blank", "Service unavailable"),
      }),
    });
    await waitFor(() => rowOf(win.el, fileId(1000)));
    const here = await targetOf(win, "Docs", ".content");
    here.onDrop(
      payloadOf(
        { id: last.id, type: "files/file" },
        { id: TRIP.id, type: "files/folder" },
      ),
      "move",
    );
    await waitFor(() => {
      if (broken)
        expect(win.ctx.calls.toast.at(-1)?.message).toBe("Service unavailable");
      else
        expect(win.sent.map((s) => s.key)).toEqual([
          `PATCH /api/files/v1/nodes/${pathId(TRIP.id)}`,
        ]);
    });
    if (broken) expect(win.sent).toEqual([]);
  });

  it("folder_never_moves_below_itself", async () => {
    // Trip sits in Docs; dragging Docs (from another window) into Trip would orphan both.
    const win = open(TRIP, [], [node(HOME, ""), DOCS]);
    const here = await targetOf(win, "Trip", ".content");
    here.onDrop(
      payloadOf(
        { id: DOCS.id, type: "files/folder" },
        { id: fileId(33), type: "files/file" },
      ),
      "move",
    );
    await waitFor(() => {
      expect(win.sent.map((s) => s.key)).toEqual([
        `PATCH /api/files/v1/nodes/${pathId(fileId(33))}`,
      ]);
    });
  });

  it("rows_on_an_external_disk_drag_as_copies", async () => {
    const disk = node(folderId(7), "Disk", { origin: "external" });
    const file = node(fileId(71), "x.pdf", { origin: "external" });
    const win = open(disk, [file]);
    await waitFor(() => rowOf(win.el, file.id));
    const source = win.sources.find((s) => s.el === rowOf(win.el, file.id));
    expect(source?.effects).toEqual(["copy"]);
  });
});
