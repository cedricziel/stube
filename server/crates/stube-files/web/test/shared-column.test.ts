import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "./mount.ts";
import { axeViolations } from "./axe.ts";
import {
  FAMILY,
  HOME,
  SPACES,
  SPACES_PATH,
  fileId,
  filesContext,
  folder,
  folderId,
  linkItem,
  node,
  objectDto,
  problem,
  shareItem,
} from "./fixtures.ts";

const ROOT = node(HOME, "");
const DOCS = node(folderId(3), "Documents");
const TAXES = node(fileId(9), "taxes.pdf");
const LEASE = node(fileId(10), "lease.pdf");
const PLAIN = node(fileId(11), "notes.txt");
const MILA = "stube:core:account:00000000-0000-7000-8000-000000000002";
const BEN = "stube:core:account:00000000-0000-7000-8000-000000000003";

const members = {
  "GET /api/v1/household/members": {
    items: [
      { id: MILA, display_name: "Mila Kim", role: "member" },
      { id: BEN, display_name: "Ben", role: "member" },
    ],
    next_cursor: null,
  },
};

const paged = (
  items: readonly unknown[],
  next_cursor: string | null = null,
) => ({
  items,
  next_cursor,
});
const listed = (
  kind: "shares" | "share-links",
  ids: readonly string[],
  cursor = "",
) =>
  `GET /api/v1/${kind}?objects=${ids.map(encodeURIComponent).join("%2C")}&limit=200${cursor}`;

const share = (id: string, subject: string) =>
  shareItem({
    id: `s-${id}-${subject}`,
    object: objectDto(id, "files/file", "x"),
    subject,
    role: "viewer",
    created_by: null,
  });
const link = (id: string, role = "viewer") =>
  linkItem({
    id: `l-${id}-${role}`,
    object: objectDto(id, "files/file", "x"),
    role,
    expires_at: "2027-01-01T00:00:00Z",
    created_by: null,
  });

/** The two answers about `ids`. */
const about = (
  ids: readonly string[],
  shares: readonly unknown[] = [],
  links: readonly unknown[] = [],
) => ({
  [listed("shares", ids)]: paged(shares),
  [listed("share-links", ids)]: paged(links),
});

const mayShare = { "POST /api/v1/authz/check": { allowed: true } };

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  Reflect.deleteProperty(HTMLElement.prototype, "clientWidth");
  Reflect.deleteProperty(HTMLElement.prototype, "clientHeight");
  document.body.replaceChildren();
});

const HOUSE = "stube:core:household:00000000-0000-7000-8000-000000000099";
const houseShare = (id: string, audience: "members" | "everyone") => ({
  ...share(id, HOUSE),
  id: `s-${id}-${audience}`,
  audience,
});
/** The spaces, with Family made for `audience`. */
const familyFor = (audience: "members" | "everyone") => ({
  [SPACES_PATH]: {
    items: [
      { id: "sp_home", kind: "home", name: null, root: HOME, state: "s1" },
      {
        id: "sp_family",
        kind: "shared",
        name: "Family",
        root: FAMILY,
        state: "s1",
        audience,
      },
    ],
  },
});

function open(
  api: Record<string, unknown>,
  route = `/folder/${HOME}`,
  width = 1200,
) {
  Object.defineProperty(HTMLElement.prototype, "clientWidth", {
    configurable: true,
    get: () => width,
  });
  // The list draws only the rows that fit it.
  Object.defineProperty(HTMLElement.prototype, "clientHeight", {
    configurable: true,
    get: () => 600,
  });
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route,
    api: { ...SPACES, ...members, ...api },
    session: { householdId: HOUSE },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx };
}

const said = (found: Element | null | undefined): string =>
  found?.textContent.replace(/\s+/g, " ").trim() ?? "";
const row = (el: HTMLElement, id: string) =>
  el.querySelector(`[data-node="${id}"]`);
const cell = (el: HTMLElement, id: string) =>
  row(el, id)?.querySelector(".shared");
const line = (el: HTMLElement) => said(el.querySelector("[data-shared-line]"));
const heading = (el: HTMLElement) => el.querySelector(".header .shared");
const circles = (el: HTMLElement, id: string) =>
  [...(cell(el, id)?.querySelectorAll("[data-initials]") ?? [])].map(said);

const one = (found: Element | null | undefined): Element => {
  if (!found) throw new Error("not there");
  return found;
};

async function until(check: () => void): Promise<void> {
  await waitFor(() => {
    check();
  });
}

const home = [DOCS, LEASE, PLAIN, TAXES];
const ids = home.map((n) => n.id);

describe("Who can see what", () => {
  it("shows_initials_and_a_link_mark_on_the_rows_that_have_them", async () => {
    const { el } = open({
      ...folder(ROOT, home),
      ...mayShare,
      ...about([HOME]),
      ...about(
        ids,
        [share(TAXES.id, MILA), share(LEASE.id, MILA), share(LEASE.id, BEN)],
        [link(LEASE.id), link(PLAIN.id, "editor"), link(DOCS.id, "uploader")],
      ),
    });

    await until(() => {
      expect(circles(el, TAXES.id)).toEqual(["MK"]);
    });
    expect(said(heading(el))).toBe("Shared");
    expect(said(cell(el, TAXES.id))).toContain("Shared with Mila Kim");
    expect(circles(el, LEASE.id)).toEqual(["MK", "B"]);
    expect(said(cell(el, LEASE.id))).toContain("Anyone with the link");
    expect(
      cell(el, PLAIN.id)?.querySelector('[title="Anyone with the link"]'),
    ).not.toBeNull();
    // An upload link shows nobody the folder.
    expect(
      cell(el, DOCS.id)?.querySelector('[title="Anyone with the link"]'),
    ).toBeNull();
    expect(line(el)).toBe("");
    expect(await axeViolations(el)).toEqual([]);
  });

  it("says_once_what_a_parent_shares_and_shows_only_what_rows_add", async () => {
    const inside = [TAXES, LEASE];
    const { el } = open(
      {
        ...folder(DOCS, inside, [ROOT]),
        ...mayShare,
        ...about(
          [HOME, DOCS.id],
          [share(DOCS.id, MILA), share(DOCS.id, BEN)],
          [link(DOCS.id)],
        ),
        ...about(
          inside.map((n) => n.id),
          [share(TAXES.id, MILA)],
        ),
      },
      `/folder/${DOCS.id}`,
    );

    await until(() => {
      expect(line(el)).toBe(
        "Everything in here is shared with Mila Kim and 1 other. Anyone with the link can see it",
      );
    });
    await until(() => {
      expect(heading(el)).not.toBeNull();
    });
    expect(circles(el, TAXES.id)).toEqual([]);
  });

  it("has_no_column_where_the_space_root_may_not_be_shared", async () => {
    const { el, ctx } = open(
      {
        ...folder(DOCS, [TAXES], [ROOT]),
        "POST /api/v1/authz/check": { allowed: false },
      },
      `/folder/${DOCS.id}`,
    );

    await until(() => {
      expect(ctx.calls.api).toContain("POST /api/v1/authz/check");
    });
    expect(row(el, TAXES.id)).not.toBeNull();
    expect(heading(el)).toBeNull();
    expect(cell(el, TAXES.id)).toBeNull();
    expect(ctx.calls.api.filter((call) => call.includes("objects="))).toEqual(
      [],
    );
  });

  it("has_no_column_when_the_path_stops_short_of_a_space", async () => {
    const { el, ctx } = open(
      { ...folder(DOCS, [TAXES]), ...mayShare },
      `/folder/${DOCS.id}`,
    );

    await until(() => {
      expect(row(el, TAXES.id)).not.toBeNull();
    });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(heading(el)).toBeNull();
    expect(line(el)).toBe("");
    expect(ctx.calls.api.filter((call) => call.includes("objects="))).toEqual(
      [],
    );
  });

  it("says_who_sees_family_even_to_one_who_may_not_share", async () => {
    const family = node(FAMILY, "");
    const { el } = open(
      {
        ...folder(family, [TAXES]),
        "POST /api/v1/authz/check": { allowed: false },
      },
      `/folder/${FAMILY}`,
    );

    await until(() => {
      expect(line(el)).toBe("Everyone at home can see what's in here");
    });
    expect(heading(el)).toBeNull();
  });

  it("words_familys_line_by_who_the_space_is_for", async () => {
    const family = node(FAMILY, "");
    const { el } = open(
      {
        ...familyFor("members"),
        ...folder(family, [TAXES]),
        "POST /api/v1/authz/check": { allowed: false },
      },
      `/folder/${FAMILY}`,
    );

    await until(() => {
      expect(line(el)).toBe("Household members can see what's in here");
    });
  });

  it("says_when_something_reaches_further_than_a_members_space", async () => {
    const family = node(FAMILY, "");
    const { el } = open(
      {
        ...familyFor("members"),
        ...folder(family, [LEASE, TAXES]),
        ...mayShare,
        ...about([FAMILY], [houseShare(FAMILY, "everyone")]),
        ...about([LEASE.id, TAXES.id], [houseShare(TAXES.id, "members")]),
      },
      `/folder/${FAMILY}`,
    );

    await until(() => {
      expect(line(el)).toBe(
        "Household members can see what's in here. Also shared with everyone at home",
      );
    });
    await until(() => {
      expect(heading(el)).not.toBeNull();
      expect(said(cell(el, TAXES.id))).toBe("");
    });
  });

  it("keeps_a_wider_household_share_on_the_row", async () => {
    const inside = [LEASE, PLAIN, TAXES];
    const { el } = open(
      {
        ...folder(DOCS, inside, [ROOT]),
        ...mayShare,
        ...about([HOME, DOCS.id], [houseShare(DOCS.id, "members")]),
        ...about(
          inside.map((n) => n.id),
          [
            houseShare(LEASE.id, "members"),
            // Both on one item: the wider one is what counts.
            houseShare(TAXES.id, "everyone"),
            houseShare(TAXES.id, "members"),
          ],
        ),
      },
      `/folder/${DOCS.id}`,
    );

    await until(() => {
      expect(said(cell(el, TAXES.id))).toBe("Shared with Everyone at home");
    });
    expect(said(cell(el, LEASE.id))).toBe("");
    expect(line(el)).toBe(
      "Everything in here is shared with household members",
    );
  });

  it("asks_only_about_the_path_where_no_column_shows", async () => {
    const { el, ctx } = open(
      {
        ...folder(ROOT, [TAXES]),
        ...mayShare,
        ...about([HOME], [share(HOME, MILA)]),
      },
      `/folder/${HOME}`,
      500,
    );

    await until(() => {
      expect(line(el)).toBe("Everything in here is shared with Mila Kim");
    });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(
      ctx.calls.api.filter((call) =>
        call.includes(encodeURIComponent(TAXES.id)),
      ),
    ).toEqual([]);
  });

  it("keeps_reading_the_members_after_the_folder_is_left", async () => {
    const { el, ctx } = open({
      ...folder(ROOT, [DOCS]),
      ...folder(DOCS, [TAXES], [ROOT]),
      ...mayShare,
      ...about([HOME], [share(HOME, BEN)]),
    });
    const fetch = vi.spyOn(ctx.api, "fetch");
    const asked = () =>
      fetch.mock.calls.find(([path]) => path.includes("/household/members"));

    await until(() => {
      expect(asked()).toBeDefined();
    });
    fireEvent.dblClick(one(row(el, DOCS.id)?.closest('[role="option"]')));
    await until(() => {
      expect(row(el, TAXES.id)).not.toBeNull();
    });
    expect(asked()?.[1]?.signal?.aborted).toBe(false);
  });

  it("shows_neither_column_nor_line_when_a_request_fails", async () => {
    const { el, ctx } = open(
      {
        ...folder(DOCS, [TAXES], [ROOT]),
        ...mayShare,
        ...about([HOME, DOCS.id], [share(DOCS.id, MILA)]),
        [listed("shares", [TAXES.id])]: () =>
          problem(400, "urn:stube:problem:validation"),
        [listed("share-links", [TAXES.id])]: paged([]),
      },
      `/folder/${DOCS.id}`,
    );

    await until(() => {
      expect(ctx.calls.api).toContain(listed("shares", [TAXES.id]));
    });
    await until(() => {
      expect(heading(el)).toBeNull();
      expect(line(el)).toBe("");
    });
  });

  it("drops_familys_line_too_when_a_request_fails", async () => {
    const family = node(FAMILY, "");
    let fail = (): void => undefined;
    const answered = new Promise<Response>((resolve) => {
      fail = () => {
        resolve(problem(500, "about:blank"));
      };
    });
    const { el } = open(
      {
        ...folder(family, [TAXES]),
        ...mayShare,
        ...about([FAMILY], [], [link(FAMILY)]),
        [listed("shares", [TAXES.id])]: () => answered,
        [listed("share-links", [TAXES.id])]: paged([]),
      },
      `/folder/${FAMILY}`,
    );

    await until(() => {
      expect(line(el)).toBe(
        "Everyone at home can see what's in here. Anyone with the link can see it",
      );
    });
    fail();
    await until(() => {
      expect(line(el)).toBe("");
    });
    expect(heading(el)).toBeNull();
  });

  it("holds_familys_line_until_the_first_read_has_answered", async () => {
    const family = node(FAMILY, "");
    let answer = (): void => undefined;
    const answered = new Promise<Response>((resolve) => {
      answer = () => {
        resolve(Response.json(paged([])));
      };
    });
    const { el, ctx } = open(
      {
        ...folder(family, [TAXES]),
        ...mayShare,
        ...about([TAXES.id]),
        [listed("shares", [FAMILY])]: () => answered,
        [listed("share-links", [FAMILY])]: paged([link(FAMILY)]),
      },
      `/folder/${FAMILY}`,
    );

    await until(() => {
      expect(ctx.calls.api).toContain(listed("shares", [FAMILY]));
    });
    expect(line(el)).toBe("");
    answer();
    await until(() => {
      expect(line(el)).toBe(
        "Everyone at home can see what's in here. Anyone with the link can see it",
      );
    });
  });

  it("says_nothing_in_family_when_the_permission_check_fails", async () => {
    const family = node(FAMILY, "");
    const { el, ctx } = open(
      {
        ...folder(family, [TAXES]),
        "POST /api/v1/authz/check": () => problem(500, "about:blank"),
      },
      `/folder/${FAMILY}`,
    );

    await until(() => {
      expect(ctx.calls.api).toContain("POST /api/v1/authz/check");
    });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(row(el, TAXES.id)).not.toBeNull();
    expect(line(el)).toBe("");
  });

  it("follows_the_cursor_before_drawing_and_asks_a_hundred_at_a_time", async () => {
    const many = Array.from({ length: 250 }, (_, i) =>
      node(fileId(1000 + i), `f${String(i).padStart(3, "0")}.txt`),
    );
    const first = many.slice(0, 100).map((n) => n.id);
    const { el, ctx } = open({
      ...folder(ROOT, many),
      ...mayShare,
      ...about([HOME]),
      [listed("shares", first)]: paged([share(first[0] ?? "", MILA)], "more"),
      [listed("shares", first, "&cursor=more")]: paged([
        share(first[0] ?? "", BEN),
      ]),
      [listed("share-links", first)]: paged([]),
    });

    await until(() => {
      expect(circles(el, first[0] ?? "")).toEqual(["MK", "B"]);
    });
    const asked = ctx.calls.api.filter((call) =>
      call.startsWith("GET /api/v1/shares?objects="),
    );
    expect(
      asked.filter((call) =>
        call.includes(encodeURIComponent(many[100]?.id ?? "")),
      ),
    ).toEqual([]);
  });

  it("reads_again_after_sharing_changes_in_details", async () => {
    let shared = false;
    const { el, ctx } = open({
      ...folder(ROOT, [TAXES]),
      ...mayShare,
      ...about([HOME]),
      [listed("shares", [TAXES.id])]: () =>
        Response.json(paged(shared ? [share(TAXES.id, MILA)] : [])),
      [listed("share-links", [TAXES.id])]: paged([]),
      [`GET /api/v1/shares?object=${encodeURIComponent(TAXES.id)}&limit=200`]:
        () => Response.json(paged(shared ? [share(TAXES.id, MILA)] : [])),
      [`GET /api/v1/share-links?object=${encodeURIComponent(TAXES.id)}&limit=200`]:
        paged([]),
      "POST /api/v1/shares": () => {
        shared = true;
        return Response.json(share(TAXES.id, MILA), { status: 201 });
      },
    });
    await until(() => {
      expect(heading(el)).not.toBeNull();
    });
    fireEvent.click(one(row(el, TAXES.id)?.closest('[role="option"]')));
    fireEvent.click(one(el.querySelector('button[aria-label="Details"]')));
    const share_ = await waitFor(() => {
      const found = [...el.querySelectorAll(".sharing button")].find(
        (b) => said(b) === "Share",
      );
      if (!found) throw new Error("no Share button");
      return found;
    });
    fireEvent.click(share_);

    await until(() => {
      expect(circles(el, TAXES.id)).toEqual(["MK"]);
    });
    expect(ctx.calls.api).toContain("POST /api/v1/shares");
  });
});
