import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { mount } from "./mount.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  mountItem,
  node,
  objectDto,
  problem,
  shareItem,
} from "./fixtures.ts";

const GRACE = "stube:core:account:0190aa00-0000-7000-8000-000000000009";
const TRIPS = node(folderId(40), "Trips");
const SHARED = "GET /api/v1/shares?subject=me&limit=200";
const RESOLVE = "POST /api/v1/objects/resolve";
const MEMBERS = {
  "GET /api/v1/household/members": {
    items: [{ id: GRACE, display_name: "Grace" }],
    next_cursor: null,
  },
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
  const handle = mount(el, base);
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
      [RESOLVE]: {
        items: [objectDto(TRIPS.id, "files/folder", "Trips")],
        not_found: [],
      },
      ...MEMBERS,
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

  it("shared_with_me_names_nobody_who_is_no_member", async () => {
    const { el } = open("/shared", {
      [SHARED]: {
        items: [
          shareItem({
            id: "stube:core:share:0190aa00-0000-7000-8000-000000000041",
            object: objectDto(TRIPS.id, "files/folder", "Trips"),
            subject: "stube:core:account:00000000-0000-7000-8000-000000000001",
            role: "viewer",
            created_by:
              "stube:core:account:0190aa00-0000-7000-8000-000000000099",
          }),
        ],
        next_cursor: null,
      },
      [RESOLVE]: {
        items: [objectDto(TRIPS.id, "files/folder", "Trips")],
        not_found: [],
      },
      ...MEMBERS,
    });
    const row = await waitFor(() => rowWith(el, "Trips"));
    expect(row.textContent).toContain("Shared with you");
  });

  it("shared_with_me_names_the_whole_space_of_somebody", async () => {
    const found: object[] = [];
    const item = (n: number, space: object) => {
      const object = objectDto(folderId(70 + n), "files/folder", "not read");
      found.push({ ...object, shared_space: { folders: [], ...space } });
      return shareItem({
        id: `stube:core:share:0190aa00-0000-7000-8000-00000000007${String(n)}`,
        object,
        subject: "stube:core:account:00000000-0000-7000-8000-000000000001",
        role: "viewer",
        created_by: null,
      });
    };
    const { el } = open("/shared", {
      [SHARED]: {
        items: [
          item(1, { owner_name: "Robin", itself: true }),
          item(2, { itself: true }),
        ],
        next_cursor: null,
      },
      [RESOLVE]: { items: found, not_found: [] },
    });
    await waitFor(() => rowWith(el, "Robin's files"));
    rowWith(el, "Shared files");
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

  describe("a long trash", () => {
    const TRASH = "GET /api/files/v1/spaces/sp_family/trash?limit=200";
    const page = (from: number, count: number, next: string | null) => ({
      items: Array.from({ length: count }, (_, i) => ({
        ...node(fileId(1000 + from + i), `old-${String(from + i)}.pdf`),
        original_path: `Projects/old-${String(from + i)}.pdf`,
        trashed_at: "2026-12-01T09:00:00Z",
        trashed_by: GRACE,
        purge_at: "2026-12-31T09:00:00Z",
      })),
      next_cursor: next,
    });
    const asked = (ctx: ReturnType<typeof open>["ctx"]) =>
      ctx.calls.api.filter((call) => call.includes("/trash?"));
    /** Rows are 56 px high. */
    const scrollTo = (el: HTMLElement, index: number) => {
      const list = el.querySelector<HTMLElement>("[role=listbox]");
      if (!list) throw new Error("no list");
      list.scrollTop = index * 56;
      fireEvent.scroll(list);
    };
    /** How many rows a screen reader is told of; -1 while more are to come. */
    const rowSet = (el: HTMLElement) =>
      el.querySelector("[role=option]")?.getAttribute("aria-setsize");
    /** Long enough for any request that would have been made to be made. */
    const settle = () => new Promise((resolve) => setTimeout(resolve, 50));

    it("shows_its_first_page_and_reads_the_next_near_the_end", async () => {
      const { el, ctx } = open("/trash/sp_family", {
        [TRASH]: page(0, 200, "c1"),
        [`${TRASH}&cursor=c1`]: page(200, 5, null),
      });
      await waitFor(() => rowWith(el, "old-0.pdf"));
      await settle();
      expect(asked(ctx)).toEqual([TRASH]);

      scrollTo(el, 190);
      await waitFor(() => {
        expect(asked(ctx)).toEqual([TRASH, `${TRASH}&cursor=c1`]);
      });
      scrollTo(el, 204);
      await waitFor(() => rowWith(el, "old-204.pdf"));
      await settle();
      expect(asked(ctx)).toHaveLength(2);
    });

    it("a_page_that_failed_keeps_the_rows_and_offers_to_try_again", async () => {
      let fails = true;
      const { el } = open("/trash/sp_family", {
        [TRASH]: page(0, 200, "c1"),
        [`${TRASH}&cursor=c1`]: () =>
          fails
            ? problem(503, "about:blank")
            : Response.json(page(200, 5, null)),
      });
      await waitFor(() => rowWith(el, "old-0.pdf"));
      scrollTo(el, 190);
      const again = await waitFor(() => within(el).getByText("Try again"));
      rowWith(el, "old-190.pdf");

      fails = false;
      fireEvent.click(again);
      await waitFor(() => {
        expect(within(el).queryByText("Try again")).toBeNull();
        expect(rowSet(el)).toBe("205");
      });
      scrollTo(el, 204);
      await waitFor(() => rowWith(el, "old-204.pdf"));
    });

    it("a_page_of_hidden_rows_does_not_end_the_list", async () => {
      const { el } = open("/trash/sp_family", {
        [TRASH]: page(0, 0, "c1"),
        [`${TRASH}&cursor=c1`]: page(0, 1, null),
      });
      await waitFor(() => rowWith(el, "old-0.pdf"));
      expect(el.textContent).not.toContain("The trash is empty");
    });

    it("leaving_it_drops_a_page_that_is_on_its_way", async () => {
      let answer: (page: unknown) => void = () => undefined;
      const { el, ctx } = open("/trash/sp_family", {
        [SHARED]: { items: [], next_cursor: null },
        [TRASH]: page(0, 200, "c1"),
        [`${TRASH}&cursor=c1`]: () =>
          new Promise((resolve) => {
            answer = resolve;
          }),
      });
      await waitFor(() => rowWith(el, "old-0.pdf"));
      scrollTo(el, 190);
      await waitFor(() => {
        expect(asked(ctx)).toHaveLength(2);
      });
      ctx.navigate("/shared");
      await waitFor(() => within(el).getByText("Nothing is shared with you"));
      answer(Response.json(page(200, 5, null)));
      await settle();
      expect(el.querySelector("[data-entry]")).toBeNull();
    });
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
          items: [mountItem({ folder: TRIPS.id })],
        },
        "GET /api/files/v1/mounts/available": { items: [] },
        ...folder(TRIPS, [], [node(HOME, "")]),
      },
      "admin",
    );
    await waitFor(() => {
      expect(admin.el.querySelector("[data-mount]")?.textContent).toContain(
        "Trips",
      );
    });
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
