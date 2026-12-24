import type { ObjectRef } from "@stube/sdk";
import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { mount } from "../src/index.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
  objectDto,
  shareItem,
} from "./fixtures.ts";

const GRACE = "stube:core:account:0190aa00-0000-7000-8000-000000000009";
const TRIPS = node(folderId(40), "Trips");
const SHARED = "GET /api/v1/shares?subject=me&limit=200";
const TITLES: Record<string, ObjectRef> = {
  [TRIPS.id]: { id: TRIPS.id, type: "files/folder", title: "Trips" },
  [GRACE]: { id: GRACE, type: "core/account", title: "Grace" },
};

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

function open(
  route: string,
  api: Record<string, unknown> = {},
  role = "member",
) {
  const el = document.createElement("div");
  document.body.append(el);
  const base = filesContext({
    route,
    api: { ...SPACES, ...api },
    session: { role },
  });
  const ctx = {
    ...base,
    objects: {
      ...base.objects,
      resolve: (ids: readonly string[]) =>
        Promise.resolve(ids.flatMap((id) => TITLES[id] ?? [])),
    },
  };
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx: base };
}

const rowWith = (el: HTMLElement, text: string): HTMLElement => {
  const row = [...el.querySelectorAll<HTMLElement>("[data-entry]")].find((r) =>
    r.textContent.includes(text),
  );
  if (!row) throw new Error(`no row with ${text}`);
  return row;
};

const link = (el: HTMLElement, name: string): HTMLElement => {
  const found = [
    ...el.querySelectorAll<HTMLElement>("nav[aria-label=Places] button"),
  ].find((b) => b.textContent.trim() === name);
  if (!found) throw new Error(`no ${name} link`);
  return found;
};

describe("Files places", () => {
  it("shared_with_me_lists_sharer", async () => {
    const { el, ctx } = open("/shared", {
      [SHARED]: {
        items: [
          shareItem({
            id: "stube:core:share:0190aa00-0000-7000-8000-000000000041",
            object: objectDto(TRIPS.id, "files/folder", "Trips"),
            subject: "stube:core:account:00000000-0000-7000-8000-000000000001",
            role: "viewer",
            created_by: GRACE,
          }),
          // The same folder through the household, as editor, with a bare sharer uuid.
          shareItem({
            id: "stube:core:share:0190aa00-0000-7000-8000-000000000044",
            object: objectDto(TRIPS.id, "files/folder", "Trips"),
            subject:
              "stube:core:household:00000000-0000-7000-8000-000000000002",
            role: "editor",
            created_by: GRACE.slice("stube:core:account:".length),
          }),
          shareItem({
            id: "stube:core:share:0190aa00-0000-7000-8000-000000000042",
            object: objectDto(
              "stube:photos:album:0190aa00-0000-7000-8000-000000000043",
              "photos/album",
              "Hillside",
            ),
            subject: "stube:core:account:00000000-0000-7000-8000-000000000001",
            role: "viewer",
            created_by: GRACE,
          }),
        ],
        next_cursor: null,
      },
    });
    const row = await waitFor(() => rowWith(el, "Trips"));
    expect(row.textContent).toContain("Shared by Grace");
    expect(row.textContent).toContain("Can edit");
    // One row per folder; albums are Photos' to show.
    expect(el.querySelectorAll("[data-entry]")).toHaveLength(1);
    expect(ctx.calls.window).toContainEqual(["setTitle", "Shared with me"]);

    fireEvent.dblClick(row);
    expect(ctx.calls.navigate).toEqual([
      { path: `/folder/${TRIPS.id}`, replace: false },
    ]);
  });

  it("trash_lists_original_path", async () => {
    const { el } = open("/trash/sp_family", {
      "GET /api/files/v1/spaces/sp_family/trash?limit=200": {
        items: [
          {
            ...node(fileId(50), "old.pdf"),
            original_path: "Projects/2025/old.pdf",
            trashed_at: "2026-12-01T09:00:00Z",
            trashed_by: GRACE,
            purge_at: "2026-12-31T09:00:00Z",
          },
        ],
        next_cursor: null,
      },
    });
    const row = await waitFor(() => rowWith(el, "old.pdf"));
    expect(row.textContent).toContain("Projects/2025/old.pdf");
    expect(link(el, "Trash").getAttribute("aria-current")).toBe("page");
  });

  it("sidebar_offers_mounts_to_admins_only", async () => {
    const member = open("/shared", {
      [SHARED]: { items: [], next_cursor: null },
    });
    await waitFor(() => link(member.el, "Shared with me"));
    expect(() => link(member.el, "Mounts")).toThrow();

    const admin = open(
      "/mounts",
      {
        [SHARED]: { items: [], next_cursor: null },
        "GET /api/files/v1/mounts": {
          items: [
            {
              id: "stube:files:mount:0190aa00-0000-7000-8000-000000000040",
              folder: TRIPS.id,
              state: "removal_held",
              held_removals: 120,
              root_changed: false,
            },
          ],
        },
      },
      "admin",
    );
    const row = await waitFor(() => rowWith(admin.el, "Trips"));
    expect(row.textContent).toContain("Removals held");
    fireEvent.click(link(admin.el, "Shared with me"));
    expect(admin.ctx.calls.navigate.at(-1)?.path).toBe("/shared");
  });

  it("details_show_recent_activity", async () => {
    const { el } = open(`/folder/${TRIPS.id}`, {
      ...folder(TRIPS, [], [node(HOME, "")]),
      [`GET /api/v1/activity?object=${encodeURIComponent(TRIPS.id)}&limit=5`]: {
        type: "OrderedCollectionPage",
        orderedItems: [
          {
            type: "Update",
            actor: { type: "Person", id: GRACE, name: "Grace" },
            object: { id: TRIPS.id },
            published: "2026-12-02T10:00:00Z",
          },
          {
            type: "Delete",
            actor: { type: "Person", id: GRACE, name: "Grace" },
            object: { id: fileId(45), name: "plan.pdf" },
            published: "2026-12-01T12:00:00Z",
          },
          {
            type: "Create",
            actor: { type: "Person", id: GRACE },
            object: { id: TRIPS.id },
            published: "2026-12-01T10:00:00Z",
          },
        ],
      },
    });
    const details = await waitFor(() => {
      const button = el.querySelector<HTMLElement>(
        "button[aria-label=Details]",
      );
      if (!button) throw new Error("no details button");
      return button;
    });
    fireEvent.click(details);
    await waitFor(() => {
      const items = [...el.querySelectorAll("aside .activity li")].map((li) =>
        li.textContent.replace(/\s+/g, " ").trim(),
      );
      expect(items).toEqual([
        "Grace changed it Dec 2, 2026, 10:00 AM",
        "Grace trashed plan.pdf Dec 1, 2026, 12:00 PM",
        "Someone created it Dec 1, 2026, 10:00 AM",
      ]);
    });
  });
});
