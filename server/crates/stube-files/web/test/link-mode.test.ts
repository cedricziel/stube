import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "../src/index.ts";
import { pathId } from "../src/api.ts";
import {
  HOME,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
} from "./fixtures.ts";

const TRIP = node(folderId(20), "Trip");
const DAY = node(folderId(21), "Day 1");
const BEACH = node(fileId(22), "beach.jpg", { media_type: "image/jpeg" });
const archive = (id: string): string =>
  `GET /api/files/v1/folders/${pathId(id)}/archive`;

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

const crumbs = (el: HTMLElement): string[] =>
  [...el.querySelectorAll("nav[aria-label=Breadcrumb] li")].map((li) =>
    li.textContent.trim(),
  );

const rows = (el: HTMLElement): string[] =>
  [...el.querySelectorAll<HTMLElement>("[data-node]")].map(
    (row) => row.dataset["node"] ?? "",
  );

describe("Link mode", () => {
  it("file_only_link_host_hides_zip", async () => {
    const el = document.createElement("div");
    document.body.append(el);
    const ctx = filesContext({
      session: { kind: "link" },
      intent: { kind: "open", objects: [{id:TRIP.id,type:"files/folder"}] },
      api: folder(TRIP,[BEACH]),
      save: () => Promise.resolve({saved:true}),
    });
    const handle = mount(el,ctx);
    cleanup.push(() => handle.unmount());
    await waitFor(() => {expect(rows(el)).toEqual([BEACH.id]);});
    expect(el.textContent).not.toContain("Download folder");
  });

  it("link_mode_is_read_only_rooted_at_link", async () => {
    const el = document.createElement("div");
    document.body.append(el);
    const ctx = filesContext({
      route: "/",
      session: { kind: "link" },
      intent: {
        kind: "open",
        objects: [{ id: TRIP.id, type: "files/folder" }],
      },
      api: {
        // The server may name ancestors above the link; they are never shown.
        ...folder(TRIP, [DAY, BEACH], [node(HOME, "")]),
        ...folder(DAY, [], [node(HOME, ""), TRIP]),
        [archive(TRIP.id)]: () =>
          new Response("PK", {
            headers: { "content-type": "application/zip" },
          }),
      },
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());

    await waitFor(() => {
      expect(rows(el)).toEqual([DAY.id, BEACH.id]);
    });
    expect(crumbs(el)).toEqual(["Trip"]);
    // Read-only: no places, no upload, no new folder, no details, no sharing.
    expect(el.querySelector("nav[aria-label=Places]")).toBeNull();
    for (const label of ["Upload", "New folder", "Details", "Places"])
      expect(el.querySelector(`button[aria-label="${label}"]`)).toBeNull();
    // Nothing a link may not read was asked for.
    expect(
      ctx.calls.api.filter((call) =>
        /\/spaces|\/changes|\/settings|\/household|\/shares|\/authz/.test(call),
      ),
    ).toEqual([]);

    // The folder downloads as one ZIP named after it.
    const saved: string[] = [];
    const from: string[] = [];
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
      this: HTMLAnchorElement,
    ) {
      saved.push(this.download);
      from.push(new URL(this.href).protocol);
    });
    const download = [...el.querySelectorAll("button")].find(
      (b) => b.textContent.trim() === "Download folder",
    );
    if (!download) throw new Error("no Download folder");
    fireEvent.click(download);
    await waitFor(() => {
      expect(saved).toEqual(["Trip.zip"]);
    });
    expect(ctx.calls.api).toContain(archive(TRIP.id));
    // A link signs its requests in the page, which a browser's own download would not.
    expect(from).toEqual(["blob:"]);

    // Opening a subfolder stays inside the link; the trail starts at its root.
    const listbox = el.querySelector<HTMLElement>("[role=listbox]");
    if (!listbox) throw new Error("no list");
    fireEvent.keyDown(listbox, { key: "Enter" });
    await waitFor(() => {
      expect(crumbs(el)).toEqual(["Trip", "Day 1"]);
    });
    expect(ctx.calls.navigate.at(-1)?.path).toBe(`/folder/${DAY.id}`);
  });

  it("link_trail_never_climbs_above_its_root", async () => {
    const el = document.createElement("div");
    document.body.append(el);
    const ctx = filesContext({
      route: `/folder/${DAY.id}`,
      session: { kind: "link" },
      intent: {
        kind: "open",
        objects: [{ id: TRIP.id, type: "files/folder" }],
      },
      api: {
        // A path that does not name the link's root leaves nothing to show above the folder.
        ...folder(TRIP, [DAY, BEACH]),
        ...folder(DAY, [], [node(HOME, "")]),
      },
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());

    await waitFor(() => {
      expect(crumbs(el)).toEqual(["Day 1"]);
    });
    // Nothing above the root offers a way up.
    expect(el.querySelectorAll("nav[aria-label=Breadcrumb] a")).toHaveLength(0);
  });
});
