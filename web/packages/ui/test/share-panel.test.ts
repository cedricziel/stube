import type { ObjectRef } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { cleanup, render, screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { beforeAll, describe, expect, it, vi } from "vitest";
import { SharePanel } from "../src/index.ts";
import { axeViolations } from "./axe.ts";

// The panel fetches its body when first drawn. On a busy machine that takes longer than a test
// waits for an element.
beforeAll(async () => {
  await import("../src/SharePanelBody.svelte");
}, 60_000);

const OBJECT = "stube:files:file:0190aa00-0000-7000-8000-000000000051";
const GRACE = "stube:core:account:0190aa00-0000-7000-8000-000000000009";
const HEIDI = "stube:core:account:0190aa00-0000-7000-8000-00000000000a";
const SHARE = "0190aa00-0000-7000-8000-000000000071";
const object = encodeURIComponent(OBJECT);
const formats = { date: (iso: string) => iso };

const share = {
  id: `stube:core:share:${SHARE}`,
  object: {
    id: OBJECT,
    type: "files/file",
    title: "Plan.txt",
    icon: "file",
    updated_at: "2026-12-01T10:00:00Z",
    deep_link: `/app/files/${OBJECT}`,
  },
  subject: GRACE,
  role: "editor",
  expires_at: null,
  created_at: "2026-12-01T10:00:00Z",
  created_by: GRACE,
};

/** Opens the "Share with" list and chooses `name`. */
async function pick(
  user: ReturnType<typeof userEvent.setup>,
  name: string,
): Promise<void> {
  await user.click(screen.getByRole("combobox", { name: "Share with" }));
  await user.click(screen.getByRole("option", { name }));
}

function panel(
  api: Record<string, unknown>,
  props: Record<string, unknown> = {},
  resolve?: (ids: readonly string[]) => Promise<ObjectRef[]>,
) {
  const ctx = createTestContext({
    api: {
      "POST /api/v1/authz/check": { allowed: true },
      [`GET /api/v1/shares?object=${object}&limit=200`]: {
        items: [share],
        next_cursor: null,
      },
      [`GET /api/v1/share-links?object=${object}&limit=200`]: {
        items: [],
        next_cursor: null,
      },
      "GET /api/v1/household/members": {
        items: [
          { id: GRACE, display_name: "Grace", role: "member" },
          { id: HEIDI, display_name: "Heidi", role: "member" },
        ],
        next_cursor: null,
      },
      ...api,
    },
  });
  if (resolve) Object.assign(ctx.objects, { resolve });
  render(SharePanel, { ctx, object: OBJECT, formats, ...props });
  return ctx;
}

describe("SharePanel", () => {
  it("lists_who_has_access_and_removes_one", async () => {
    const user = userEvent.setup();
    const ctx = panel({
      [`DELETE /api/v1/shares/${share.id}`]: new Response(null, {
        status: 204,
      }),
    });

    expect(await screen.findByText("Can edit")).toBeTruthy();
    await user.click(
      screen.getByRole("button", { name: "Remove access for Grace" }),
    );

    expect(ctx.calls.api).toContain(`DELETE /api/v1/shares/${share.id}`);
  });

  it("asks_before_removing_where_the_owner_wants_that", async () => {
    const user = userEvent.setup();
    const ctx = panel(
      {
        [`DELETE /api/v1/shares/${share.id}`]: new Response(null, {
          status: 204,
        }),
      },
      { confirmRemove: (who: string) => `Stop sharing with ${who}?` },
    );
    const remove = () =>
      screen.getByRole("button", { name: "Remove access for Grace" });
    const deleted = () =>
      ctx.calls.api.filter((call) => call.startsWith("DELETE"));
    await screen.findByText("Can edit");

    await user.click(remove());
    expect(screen.getByText("Stop sharing with Grace?")).toBeTruthy();
    expect(document.activeElement).toBe(
      screen.getByRole("button", { name: "Cancel" }),
    );
    expect(await axeViolations(document.body)).toEqual([]);

    await user.keyboard("{Escape}");
    expect(screen.queryByText("Stop sharing with Grace?")).toBeNull();
    expect(document.activeElement).toBe(remove());

    await user.click(remove());
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(deleted()).toEqual([]);

    await user.click(remove());
    await user.click(screen.getByRole("button", { name: "Stop sharing" }));
    expect(deleted()).toEqual([`DELETE /api/v1/shares/${share.id}`]);
  });

  it("access_that_already_ended_leaves_the_list_without_an_error", async () => {
    const user = userEvent.setup();
    let ended = false;
    const ctx = panel({
      [`GET /api/v1/shares?object=${object}&limit=200`]: () =>
        Response.json({ items: ended ? [] : [share], next_cursor: null }),
      [`DELETE /api/v1/shares/${share.id}`]: () =>
        Response.json(
          {
            type: "urn:stube:problem:not-found",
            title: "Not Found",
            status: 404,
          },
          { status: 404 },
        ),
    });
    await screen.findByText("Can edit");
    // Grace left meanwhile.
    ended = true;

    await user.click(
      screen.getByRole("button", { name: "Remove access for Grace" }),
    );

    await waitFor(() => {
      expect(screen.queryByText("Can edit")).toBeNull();
    });
    expect(ctx.calls.toast).toEqual([]);
  });

  it("revokes_a_view_link_by_its_full_id", async () => {
    const user = userEvent.setup();
    const link = "stube:core:link:0190aa00-0000-7000-8000-000000000081";
    const ctx = panel({
      [`GET /api/v1/share-links?object=${object}&limit=200`]: {
        items: [
          {
            ...share,
            id: link,
            role: "viewer",
            expires_at: "2026-12-31T10:00:00Z",
            has_password: false,
          },
        ],
        next_cursor: null,
      },
      [`DELETE /api/v1/share-links/${link}`]: new Response(null, {
        status: 204,
      }),
    });

    await user.click(
      await screen.findByRole("button", { name: "Revoke link" }),
    );

    expect(ctx.calls.api).toContain(`DELETE /api/v1/share-links/${link}`);
  });

  // The core resolves no `core/account` and leaves what it does not resolve out of its answer.
  const GROUP = "stube:core:group:0190aa00-0000-7000-8000-000000000021";
  const GONE = "stube:core:account:0190aa00-0000-7000-8000-00000000000f";
  const asTheCoreResolves = (ids: readonly string[]) =>
    Promise.resolve(
      ids
        .filter((id) => id === GROUP)
        .map((id) => ({ id, type: "core/group", title: "Cousins" })),
    );

  it("names_accounts_from_the_member_list_and_the_rest_from_resolve", async () => {
    const ctx = createTestContext();
    const me = ctx.session.accountId ?? "";
    let answer: (response: Response) => void = () => undefined;
    const members = new Promise<Response>((resolve) => {
      answer = resolve;
    });
    panel(
      {
        [`GET /api/v1/shares?object=${object}&limit=200`]: {
          items: [GRACE, HEIDI, me, GROUP, GONE].map((subject, i) => ({
            ...share,
            id: `${share.id}${String(i)}`,
            subject,
          })),
          next_cursor: null,
        },
        "GET /api/v1/household/members": () => members,
      },
      {},
      asTheCoreResolves,
    );

    // The shares are listed before the members have arrived.
    expect(await screen.findByText("Cousins")).toBeTruthy();
    answer(
      Response.json({
        items: [
          { id: me, display_name: "Ada", role: "owner" },
          { id: GRACE, display_name: "Grace", role: "member" },
          { id: HEIDI, display_name: "Heidi", role: "guest" },
        ],
        next_cursor: null,
      }),
    );

    for (const name of ["Grace", "Heidi", "Ada", "Cousins", "Someone"])
      expect(await screen.findByText(name, { selector: ".who" })).toBeTruthy();
  });

  it("offers_sharing_and_links_to_those_who_may_share", async () => {
    panel({});

    expect(
      await screen.findByRole("button", { name: "Create link" }),
    ).toBeTruthy();
    expect(await screen.findByRole("button", { name: "Share" })).toBeTruthy();
  });

  it("says_only_that_to_those_who_may_not_share", async () => {
    panel({ "POST /api/v1/authz/check": { allowed: false } });

    expect(
      await screen.findByText(
        "Only people who can share this item see who has access.",
      ),
    ).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Create link" })).toBeNull();
  });

  it("an_album_is_shared_with_the_household_for_looking_only", async () => {
    const user = userEvent.setup();
    let sent: unknown = null;
    const ctx = panel(
      {
        [`GET /api/v1/shares?object=${object}&limit=200`]: {
          items: [],
          next_cursor: null,
        },
        "POST /api/v1/shares": async (request: Request) => {
          sent = await request.json();
          return Response.json({ ...share, id: SHARE }, { status: 201 });
        },
      },
      { roles: { viewer: "Can view" }, links: false, everyone: true },
    );

    await screen.findByRole("combobox", { name: "Share with" });
    expect(
      screen.getByText(
        "“Everyone in the household” also includes people who join later. Guests cannot see it.",
      ),
    ).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Create link" })).toBeNull();
    expect(screen.queryByRole("combobox", { name: "Access" })).toBeNull();

    await pick(user, "Everyone in the household");
    await user.click(screen.getByRole("button", { name: "Share" }));

    expect(sent).toEqual({
      object: OBJECT,
      subject: ctx.session.householdId,
      role: "viewer",
      audience: "members",
    });
  });

  it("without_links_listed_an_unshared_album_is_only_said_to_be_unshared_at_home", async () => {
    panel(
      {
        [`GET /api/v1/shares?object=${object}&limit=200`]: {
          items: [],
          next_cursor: null,
        },
      },
      { roles: { viewer: "Can view" }, links: false, everyone: true },
    );

    // A guest link may exist and is not listed here, so nothing says "Only you".
    expect(
      await screen.findByText("Not shared with anyone at home"),
    ).toBeTruthy();
    expect(screen.queryByText("Only you")).toBeNull();
  });

  it("people_come_before_everyone_and_one_click_never_shares_with_everyone", async () => {
    const user = userEvent.setup();
    let sent: unknown = null;
    panel(
      {
        [`GET /api/v1/shares?object=${object}&limit=200`]: {
          items: [],
          next_cursor: null,
        },
        "POST /api/v1/shares": async (request: Request) => {
          sent = await request.json();
          return Response.json({ ...share, id: SHARE }, { status: 201 });
        },
      },
      { roles: { viewer: "Can view" }, links: false, everyone: true },
    );

    const person = await screen.findByRole("combobox", { name: "Share with" });
    expect(person.textContent).toContain("Grace");
    await user.click(person);
    expect(
      screen.getAllByRole("option").map((option) => option.textContent.trim()),
    ).toEqual(["Grace", "Heidi", "Everyone in the household"]);
    await user.keyboard("{Escape}");

    await user.click(screen.getByRole("button", { name: "Share" }));

    expect(sent).toMatchObject({ subject: GRACE });
    expect(sent).not.toHaveProperty("audience");
  });

  it("everyone_alone_is_not_picked_until_the_person_does", async () => {
    const user = userEvent.setup();
    let sent: unknown = null;
    const ctx = panel(
      {
        [`GET /api/v1/shares?object=${object}&limit=200`]: {
          items: [],
          next_cursor: null,
        },
        "GET /api/v1/household/members": {
          items: [],
          next_cursor: null,
        },
        "POST /api/v1/shares": async (request: Request) => {
          sent = await request.json();
          return Response.json({ ...share, id: SHARE }, { status: 201 });
        },
      },
      { roles: { viewer: "Can view" }, links: false, everyone: true },
    );

    await screen.findByRole("combobox", { name: "Share with" });
    const button = screen.getByRole<HTMLButtonElement>("button", {
      name: "Share",
    });
    expect(button.disabled).toBe(true);

    await pick(user, "Everyone in the household");
    await user.click(screen.getByRole("button", { name: "Share" }));

    expect(sent).toMatchObject({ subject: ctx.session.householdId });
  });

  it("after_a_share_the_next_person_is_offered_not_everyone", async () => {
    const user = userEvent.setup();
    const shared: unknown[] = [];
    panel(
      {
        [`GET /api/v1/shares?object=${object}&limit=200`]: () =>
          Response.json({ items: shared, next_cursor: null }),
        "POST /api/v1/shares": async (request: Request) => {
          const body = (await request.json()) as { subject: string };
          shared.push({
            ...share,
            id: `stube:core:share:${SHARE}`,
            subject: body.subject,
            role: "viewer",
          });
          return Response.json({ ...share, id: SHARE }, { status: 201 });
        },
      },
      { roles: { viewer: "Can view" }, links: false, everyone: true },
    );

    const person = await screen.findByRole("combobox", { name: "Share with" });
    await user.click(screen.getByRole("button", { name: "Share" }));

    await waitFor(() => {
      expect(person.textContent).toContain("Heidi");
    });
    expect(person.textContent).not.toContain("Everyone");
  });

  it("a_dialog_with_its_own_title_leaves_out_the_heading_and_keeps_the_name", async () => {
    panel({}, { heading: false });

    await screen.findByRole("button", { name: "Share" });

    expect(screen.queryByRole("heading", { name: "Sharing" })).toBeNull();
    expect(screen.getByRole("region", { name: "Sharing" })).toBeTruthy();
  });

  it("the_heading_is_there_by_default", async () => {
    panel({});

    expect(
      await screen.findByRole("heading", { name: "Sharing" }),
    ).toBeTruthy();
  });

  it("guests_are_not_offered_an_album", async () => {
    const user = userEvent.setup();
    panel(
      {
        [`GET /api/v1/shares?object=${object}&limit=200`]: {
          items: [],
          next_cursor: null,
        },
        "GET /api/v1/household/members": {
          items: [
            { id: GRACE, display_name: "Grace", role: "member" },
            { id: HEIDI, display_name: "Heidi", role: "guest" },
          ],
          next_cursor: null,
        },
      },
      { roles: { viewer: "Can view" }, links: false, everyone: true },
    );

    await user.click(
      await screen.findByRole("combobox", { name: "Share with" }),
    );

    expect(
      screen.getAllByRole("option").map((option) => option.textContent.trim()),
    ).toEqual(["Grace", "Everyone in the household"]);
  });

  it("tells_its_owner_after_a_share_and_after_a_removal", async () => {
    const user = userEvent.setup();
    const onchange = vi.fn();
    panel(
      {
        [`DELETE /api/v1/shares/${share.id}`]: new Response(null, {
          status: 204,
        }),
        "POST /api/v1/shares": Response.json(share, { status: 201 }),
      },
      { onchange },
    );

    await user.click(await screen.findByRole("button", { name: "Share" }));
    await waitFor(() => {
      expect(onchange).toHaveBeenCalledTimes(1);
    });
    await user.click(
      screen.getByRole("button", { name: "Remove access for Grace" }),
    );
    await waitFor(() => {
      expect(onchange).toHaveBeenCalledTimes(2);
    });
  });

  it("a_household_share_is_named_for_everyone_and_not_offered_twice", async () => {
    panel(
      {
        [`GET /api/v1/shares?object=${object}&limit=200`]: {
          items: [
            {
              ...share,
              subject:
                "stube:core:household:00000000-0000-7000-8000-000000000002",
              audience: "members",
              role: "viewer",
            },
          ],
          next_cursor: null,
        },
      },
      { roles: { viewer: "Can view" }, links: false, everyone: true },
    );

    expect(await screen.findByText("Can view")).toBeTruthy();
    expect(screen.getAllByText("Everyone in the household")).toHaveLength(1);
    expect(screen.queryByText("Household, members")).toBeNull();
  });

  const HOUSEHOLD = "stube:core:household:00000000-0000-7000-8000-000000000002";
  const EVERYONE = "00000000-0000-7000-8000-0000000000e1";
  const forAll = {
    ...share,
    id: `stube:core:share:${EVERYONE}`,
    subject: HOUSEHOLD,
    audience: "members",
  };
  /** An album's panel: the owner may let people add, and changes that on their row. */
  const ALBUM = {
    roles: { viewer: "Can view", contributor: "Can view and add" },
    links: false,
    everyone: true,
    changeRoles: true,
  };
  const listing = (items: readonly unknown[]) => ({
    [`GET /api/v1/shares?object=${object}&limit=200`]: () =>
      Promise.resolve(Response.json({ items, next_cursor: null })),
  });
  it("only offers versioned direct member roles in member mode", async () => {
    const versioned = { ...share, etag: '"1"' };
    panel(
      listing([
        versioned,
        { ...share, id: "legacy", subject: HEIDI },
        { ...forAll, etag: '"2"' },
        { ...versioned, id: "group", subject: "stube:core:group:family" },
        { ...versioned, id: "unknown", subject: "stube:core:account:former" },
        { ...versioned, id: "other", role: "uploader" },
      ]),
      { changeRoles: "members" },
    );
    const role = await screen.findByRole("combobox", {
      name: "Access for Grace",
    });
    expect(screen.getAllByRole("combobox", { name: /Access for/ })).toEqual([
      role,
    ]);
    expect(await axeViolations(document.body)).toEqual([]);
  });

  /** The core's shares: a post for the same subject changes the role and keeps the id. */
  function shares(...start: Record<string, unknown>[]) {
    const items = start;
    const sent: Record<string, unknown>[] = [];
    return {
      sent,
      api: {
        ...listing(items),
        "POST /api/v1/shares": async (request: Request) => {
          const body = (await request.json()) as Record<string, unknown>;
          sent.push(body);
          const at = items.findIndex((s) => s["subject"] === body["subject"]);
          items[at] = { ...items[at], role: body["role"] };
          return Response.json(items[at], { status: 201 });
        },
      },
    };
  }
  async function choose(
    user: ReturnType<typeof userEvent.setup>,
    row: string,
    role: string,
  ): Promise<void> {
    await user.click(
      await screen.findByRole("combobox", { name: `Access for ${row}` }),
    );
    await user.click(screen.getByRole("option", { name: role }));
  }

  describe("closed while a change is on its way", () => {
    const changes = [
      {
        name: "a_share",
        call: "POST /api/v1/shares",
        start: async (user: ReturnType<typeof userEvent.setup>) => {
          await user.click(
            await screen.findByRole("button", { name: "Share" }),
          );
        },
      },
      {
        name: "a_role_change",
        call: "POST /api/v1/shares",
        start: (user: ReturnType<typeof userEvent.setup>) =>
          choose(user, "Grace", "Can view and add"),
      },
      {
        name: "a_removal",
        call: `DELETE /api/v1/shares/${share.id}`,
        start: async (user: ReturnType<typeof userEvent.setup>) => {
          await user.click(
            await screen.findByRole("button", {
              name: "Remove access for Grace",
            }),
          );
        },
      },
    ];
    for (const { name, call, start } of changes)
      for (const outcome of ["done", "failed"] as const)
        it(`${name}_that_is_${outcome}_is_still_told_to_its_owner`, async () => {
          const user = userEvent.setup();
          const onchange = vi.fn();
          let answer: (response: Response) => void = () => undefined;
          const server = shares({ ...share, role: "viewer" });
          const ctx = panel(
            {
              ...server.api,
              // As a browser does it: a request that is cancelled has no answer.
              [call]: (request: Request) =>
                new Promise<Response>((resolve, reject) => {
                  answer = resolve;
                  request.signal.addEventListener("abort", () => {
                    reject(new DOMException("Aborted", "AbortError"));
                  });
                }),
            },
            { ...ALBUM, onchange },
          );
          await start(user);
          await waitFor(() => {
            expect(ctx.calls.api).toContain(call);
          });

          cleanup();
          // Told now, its owner would read what the server may not have changed yet.
          await new Promise((resolve) => setTimeout(resolve));
          expect(onchange).not.toHaveBeenCalled();
          answer(
            outcome === "done"
              ? Response.json(share)
              : new Response(null, { status: 503 }),
          );

          await waitFor(() => {
            expect(onchange).toHaveBeenCalledTimes(1);
          });
          expect(ctx.calls.toast).toEqual([]);
        });
  });

  it("changes_a_role_without_removing_the_share", async () => {
    const user = userEvent.setup();
    const onchange = vi.fn();
    const server = shares({ ...share, role: "viewer" });
    const ctx = panel(server.api, { ...ALBUM, onchange });

    await choose(user, "Grace", "Can view and add");

    await waitFor(() => {
      expect(onchange).toHaveBeenCalledTimes(1);
    });
    expect(server.sent).toEqual([
      { object: OBJECT, subject: GRACE, role: "contributor" },
    ]);
    expect(ctx.calls.api.some((call) => call.startsWith("DELETE"))).toBe(false);
    expect(
      screen.getByRole("combobox", { name: "Access for Grace" }).textContent,
    ).toContain("Can view and add");
  });

  it("keeps_the_audience_when_the_role_changes", async () => {
    const user = userEvent.setup();
    const server = shares({ ...forAll, role: "viewer" });
    panel(server.api, ALBUM);

    await choose(user, "Everyone in the household", "Can view and add");

    await waitFor(() => {
      expect(server.sent).toEqual([
        {
          object: OBJECT,
          subject: HOUSEHOLD,
          role: "contributor",
          audience: "members",
        },
      ]);
    });
  });

  it("keeps_the_expiry_when_the_role_changes", async () => {
    const user = userEvent.setup();
    const server = shares({
      ...share,
      role: "viewer",
      expires_at: "2027-01-31T10:00:00Z",
    });
    panel(server.api, ALBUM);

    await choose(user, "Grace", "Can view and add");

    await waitFor(() => {
      expect(server.sent).toEqual([
        {
          object: OBJECT,
          subject: GRACE,
          role: "contributor",
          expires_at: "2027-01-31T10:00:00Z",
        },
      ]);
    });
  });

  it("a_refused_change_shows_the_role_that_still_holds", async () => {
    const user = userEvent.setup();
    const ctx = panel(
      {
        ...listing([{ ...share, role: "viewer" }]),
        "POST /api/v1/shares": Response.json(
          {
            type: "urn:stube:problem:forbidden",
            title: "Not allowed",
            status: 403,
          },
          {
            status: 403,
            headers: { "content-type": "application/problem+json" },
          },
        ),
      },
      ALBUM,
    );

    await choose(user, "Grace", "Can view and add");

    await waitFor(() => {
      expect(JSON.stringify(ctx.calls)).toContain(
        "The access could not be changed: Not allowed",
      );
    });
    await waitFor(() => {
      expect(
        screen.getByRole("combobox", { name: "Access for Grace" }).textContent,
      ).toContain("Can view");
    });
    expect(
      screen.getByRole("combobox", { name: "Access for Grace" }).textContent,
    ).not.toContain("add");
  });

  it("the_last_choice_wins_and_no_removal_overtakes_it", async () => {
    const user = userEvent.setup();
    const server = shares({ ...share, role: "viewer" });
    const post = server.api["POST /api/v1/shares"];
    let go: () => void = () => undefined;
    const held = new Promise<void>((resolve) => {
      go = resolve;
    });
    panel(
      {
        ...server.api,
        "POST /api/v1/shares": async (request: Request) => {
          await held;
          return post(request);
        },
      },
      ALBUM,
    );

    await choose(user, "Grace", "Can view and add");
    expect(
      screen
        .getByRole("button", { name: "Remove access for Grace" })
        .hasAttribute("disabled"),
    ).toBe(true);
    await choose(user, "Grace", "Can view");
    go();

    await waitFor(() => {
      expect(server.sent.map((s) => s["role"])).toEqual([
        "contributor",
        "viewer",
      ]);
    });
    await waitFor(() => {
      expect(
        screen
          .getByRole("button", { name: "Remove access for Grace" })
          .hasAttribute("disabled"),
      ).toBe(false);
    });
  });

  describe("on a server that changes a share by its version", () => {
    /** The core's shares, each with an `etag`; a change needs the current one. */
    function versioned(start: Record<string, unknown>) {
      const items = [{ ...start, etag: '"1"' }] as Record<string, unknown>[];
      const sent: { ifMatch: string | null; body: unknown }[] = [];
      const refuse = (status: number, slug: string, title: string) =>
        Response.json(
          { type: `urn:stube:problem:${slug}`, title, status },
          { status, headers: { "content-type": "application/problem+json" } },
        );
      return {
        items,
        sent,
        api: {
          ...listing(items),
          [`PATCH /api/v1/shares/${share.id}`]: async (request: Request) => {
            const body = (await request.json()) as Record<string, unknown>;
            const ifMatch = request.headers.get("if-match");
            sent.push({ ifMatch, body });
            const [now] = items;
            if (!now) return refuse(404, "not-found", "Not found");
            if (now["etag"] !== ifMatch)
              return refuse(412, "precondition-failed", "Precondition failed");
            items[0] = {
              ...now,
              ...body,
              etag: `"${String(sent.length + 1)}"`,
            };
            return Response.json(items[0]);
          },
        },
      };
    }
    const chosen = (row: string) =>
      screen.getByRole("combobox", { name: `Access for ${row}` }).textContent;

    it("a_role_change_names_the_share_and_its_version", async () => {
      const user = userEvent.setup();
      const onchange = vi.fn();
      const server = versioned({
        ...share,
        role: "viewer",
        expires_at: "2027-01-31T10:00:00Z",
      });
      const ctx = panel(server.api, { ...ALBUM, onchange });

      await choose(user, "Grace", "Can view and add");
      await waitFor(() => {
        expect(onchange).toHaveBeenCalledTimes(1);
      });
      await choose(user, "Grace", "Can view");
      await waitFor(() => {
        expect(onchange).toHaveBeenCalledTimes(2);
      });

      // Only the role: the server keeps the expiry and the audience it has.
      expect(server.sent).toEqual([
        { ifMatch: '"1"', body: { role: "contributor" } },
        { ifMatch: '"2"', body: { role: "viewer" } },
      ]);
      expect(ctx.calls.api).not.toContain("POST /api/v1/shares");
      expect(chosen("Grace")).toContain("Can view");
    });

    it("drops queued changes when an older reload denies access", async () => {
      const user = userEvent.setup();
      const onchange = vi.fn();
      const grace = { ...share, etag: '"1"' };
      const heidi = {
        ...grace,
        subject: HEIDI,
        id: share.id.replace(/71$/, "72"),
      };
      let deny!: (response: Response) => void;
      let fail!: (error: Error) => void;
      const reload = vi
        .fn()
        .mockResolvedValueOnce(
          Response.json({ items: [grace, heidi], next_cursor: null }),
        )
        .mockImplementationOnce(
          () =>
            new Promise<Response>((resolve) => {
              deny = resolve;
            }),
        )
        .mockImplementationOnce(
          () =>
            new Promise<Response>((_, reject) => {
              fail = reject;
            }),
        );
      const ctx = panel(
        {
          [`GET /api/v1/shares?object=${object}&limit=200`]: reload,
          ...Object.fromEntries(
            [grace, heidi].map((item) => [
              `PATCH /api/v1/shares/${item.id}`,
              () => Response.json({ ...item, role: "viewer", etag: '"2"' }),
            ]),
          ),
        },
        { changeRoles: "members", onchange },
      );

      await choose(user, "Grace", "Can view");
      await choose(user, "Grace", "Can edit");
      await choose(user, "Heidi", "Can view");
      await waitFor(() => {
        expect(reload).toHaveBeenCalledTimes(3);
      });
      deny(
        Response.json(
          {
            type: "urn:stube:problem:forbidden",
            title: "Not allowed",
            status: 403,
          },
          {
            status: 403,
            headers: { "content-type": "application/problem+json" },
          },
        ),
      );
      await waitFor(() => {
        expect(onchange).toHaveBeenCalledOnce();
      });
      fail(new TypeError("Offline"));
      await waitFor(() => {
        expect(onchange).toHaveBeenCalledTimes(2);
      });
      expect(
        ctx.calls.api.filter((call) => call.startsWith("PATCH")),
      ).toHaveLength(2);
      expect(screen.getByText(/Only people who can share/)).toBeTruthy();
    });

    it("never re-grants a queued member edit if the response loses its version", async () => {
      const user = userEvent.setup();
      const onchange = vi.fn();
      const items = [{ ...share, etag: '"1"' }];
      let finish!: (response: Response) => void;
      const pending = new Promise<Response>((resolve) => {
        finish = resolve;
      });
      const ctx = panel(
        {
          ...listing(items),
          [`PATCH /api/v1/shares/${share.id}`]: () => pending,
        },
        { changeRoles: "members", onchange },
      );

      await choose(user, "Grace", "Can view");
      await choose(user, "Grace", "Can edit");
      items.length = 0;
      finish(Response.json({ ...share, role: "viewer" }));
      await waitFor(() => {
        expect(onchange).toHaveBeenCalledOnce();
      });
      expect(ctx.calls.api).not.toContain("POST /api/v1/shares");
      expect(
        screen.queryByRole("combobox", { name: "Access for Grace" }),
      ).toBeNull();
    });

    it("a_second_choice_follows_the_first_with_its_new_version", async () => {
      const user = userEvent.setup();
      const server = versioned({ ...share, role: "viewer" });
      const change = server.api[`PATCH /api/v1/shares/${share.id}`] as (
        request: Request,
      ) => Promise<Response>;
      let release: () => void = () => undefined;
      const held = new Promise<void>((resolve) => {
        release = resolve;
      });
      panel(
        {
          ...server.api,
          [`PATCH /api/v1/shares/${share.id}`]: async (request: Request) => {
            await held;
            return change(request);
          },
        },
        ALBUM,
      );

      await choose(user, "Grace", "Can view and add");
      await choose(user, "Grace", "Can view");
      release();

      await waitFor(() => {
        expect(server.sent.map((s) => s.ifMatch)).toEqual(['"1"', '"2"']);
      });
      expect(server.items[0]?.["role"]).toBe("viewer");
    });

    it("a_share_removed_elsewhere_stays_removed_and_the_panel_says_so", async () => {
      const user = userEvent.setup();
      const onchange = vi.fn();
      const server = versioned({ ...share, role: "viewer" });
      const ctx = panel(server.api, { ...ALBUM, onchange });
      await screen.findByRole("combobox", { name: "Access for Grace" });
      server.items.length = 0;

      await choose(user, "Grace", "Can view and add");

      await waitFor(() => {
        expect(ctx.calls.toast.map((t) => t.message)).toEqual([
          "Grace’s access was removed meanwhile, so it was not changed.",
        ]);
      });
      await waitFor(() => {
        expect(
          screen.queryByRole("combobox", { name: "Access for Grace" }),
        ).toBeNull();
      });
      expect(ctx.calls.api).not.toContain("POST /api/v1/shares");
      expect(server.items).toEqual([]);
      expect(onchange).toHaveBeenCalledTimes(1);
    });

    it("a_share_changed_elsewhere_is_read_again_and_not_overwritten", async () => {
      const user = userEvent.setup();
      const server = versioned({ ...share, role: "contributor" });
      const ctx = panel(server.api, ALBUM);
      await screen.findByRole("combobox", { name: "Access for Grace" });
      server.items[0] = {
        ...server.items[0],
        expires_at: "2027-01-31T10:00:00Z",
        etag: '"other"',
      };

      await choose(user, "Grace", "Can view");

      await waitFor(() => {
        expect(ctx.calls.toast.map((t) => t.message)).toEqual([
          "Grace’s access was changed meanwhile. Check it and choose again.",
        ]);
      });
      await waitFor(() => {
        expect(chosen("Grace")).toContain("Can view and add");
      });
      // The list was read again, so the next choice is made on what holds now.
      await choose(user, "Grace", "Can view");
      await waitFor(() => {
        expect(server.items[0]?.["role"]).toBe("viewer");
      });
    });
  });

  describe("where the owner wants a question before someone gains access", () => {
    interface Gained {
      who: string;
      household: boolean;
      guest: boolean;
      role: string;
      raised: boolean;
    }
    const confirmShare = (gained: Gained) =>
      `${gained.who} ${gained.raised ? "raised" : "new"} ${gained.role}${
        gained.household ? " household" : ""
      }${gained.guest ? " guest" : ""}?`;
    const button = (name: string) => screen.getByRole("button", { name });
    const members = (role: string) => ({
      "GET /api/v1/household/members": {
        items: [{ id: GRACE, display_name: "Grace", role }],
        next_cursor: null,
      },
    });

    it("asks_before_it_shares", async () => {
      const user = userEvent.setup();
      const sent: unknown[] = [];
      panel(
        {
          ...listing([]),
          "POST /api/v1/shares": async (request: Request) => {
            sent.push(await request.json());
            return Response.json(share, { status: 201 });
          },
        },
        { ...ALBUM, confirmShare },
      );
      await screen.findByRole("combobox", { name: "Share with" });

      await user.click(button("Share"));
      expect(screen.getByText("Grace new viewer?")).toBeTruthy();
      expect(document.activeElement).toBe(button("Cancel"));
      // The choice is closed, so a yes gives what the question says.
      expect(screen.queryByRole("combobox")).toBeNull();
      expect(await axeViolations(document.body)).toEqual([]);

      await user.keyboard("{Escape}");
      expect(screen.queryByText("Grace new viewer?")).toBeNull();
      expect(document.activeElement).toBe(button("Share"));

      await pick(user, "Everyone in the household");
      await user.click(screen.getByRole("combobox", { name: "Access" }));
      await user.click(
        screen.getByRole("option", { name: "Can view and add" }),
      );
      await user.click(button("Share"));
      const question = "Everyone in the household new contributor household?";
      expect(screen.getByRole("group", { name: question })).toBeTruthy();
      await user.click(button("Cancel"));
      expect(sent).toEqual([]);

      await user.click(button("Share"));
      await user.click(button("Share"));
      await waitFor(() => {
        expect(sent).toEqual([
          {
            object: OBJECT,
            subject: HOUSEHOLD,
            role: "contributor",
            audience: "members",
          },
        ]);
      });
      expect(screen.queryByText(question)).toBeNull();
    });

    it("keeps_the_form_for_a_link_while_it_asks_about_a_person", async () => {
      const user = userEvent.setup();
      const sent: unknown[] = [];
      panel(
        {
          ...listing([]),
          "POST /api/v1/share-links": async (request: Request) => {
            sent.push(await request.json());
            return Response.json(
              { id: "stube:core:link:1", url: "https://stube.example/s/#a" },
              { status: 201 },
            );
          },
        },
        {
          everyone: true,
          password: true,
          collection: {
            name: "Trip",
            kind: "list",
            one: "task",
            many: "tasks",
            count: 3,
            locale: "en",
          },
        },
      );
      await screen.findByRole("combobox", { name: "Share with" });
      const secret = () => screen.getByLabelText("Password (optional)");
      await user.type(secret(), "correct horse battery");
      await pick(user, "Grace");
      await user.click(button("Share"));
      expect(
        screen.getByText("Grace will see all 3 tasks in “Trip”."),
      ).toBeTruthy();
      expect(screen.queryByText(/also includes people/)).toBeNull();

      // A link is made next to the open question, which stays.
      expect((secret() as HTMLInputElement).value).toBe(
        "correct horse battery",
      );
      await user.click(button("Create link"));
      await screen.findByRole("button", { name: "Copy link" });
      expect(sent).toMatchObject([{ password: "correct horse battery" }]);
      expect(button("Create link")).toBeTruthy();
      expect(screen.getByText(/^Grace will see/)).toBeTruthy();

      await user.click(button("Cancel"));
      expect(screen.getByText(/also includes people/)).toBeTruthy();
      expect(button("Copy link")).toBeTruthy();
    });

    it("asks_before_it_raises_a_role", async () => {
      const user = userEvent.setup();
      const server = shares({ ...share, role: "viewer" });
      panel(server.api, { ...ALBUM, confirmShare });
      const access = () =>
        screen.getByRole("combobox", { name: "Access for Grace" });

      await choose(user, "Grace", "Can view and add");
      expect(screen.getByText("Grace raised contributor?")).toBeTruthy();
      expect(document.activeElement).toBe(button("Cancel"));
      expect(await axeViolations(document.body)).toEqual([]);
      await user.click(button("Cancel"));
      expect(document.activeElement).toBe(access());
      expect(access().textContent).toContain("Can view");
      expect(access().textContent).not.toContain("add");
      expect(server.sent).toEqual([]);

      await choose(user, "Grace", "Can view and add");
      await user.click(button("Give access"));
      await waitFor(() => {
        expect(server.sent).toHaveLength(1);
      });
      expect(document.activeElement).toBe(access());

      // Less access needs no question.
      await choose(user, "Grace", "Can view");
      await waitFor(() => {
        expect(server.sent.map((sent) => sent["role"])).toEqual([
          "contributor",
          "viewer",
        ]);
      });
      expect(screen.queryByRole("group")).toBeNull();
    });

    it("says_that_a_person_with_a_share_is_a_guest_now", async () => {
      const user = userEvent.setup();
      const server = shares({ ...share, role: "viewer" });
      panel({ ...server.api, ...members("guest") }, { ...ALBUM, confirmShare });
      await choose(user, "Grace", "Can view and add");
      expect(screen.getByText("Grace raised contributor guest?")).toBeTruthy();
    });

    it("shows_a_guest_who_has_a_share_and_a_way_to_end_it", async () => {
      panel(
        { ...listing([{ ...share, role: "viewer" }]), ...members("guest") },
        ALBUM,
      );
      expect(await screen.findByText("Guest, can’t see this now")).toBeTruthy();
      expect(button("Remove access for Grace")).toBeTruthy();
      expect(await axeViolations(document.body)).toEqual([]);
    });

    it("has_one_question_open_at_a_time", async () => {
      const user = userEvent.setup();
      panel(shares({ ...share, role: "viewer" }).api, {
        ...ALBUM,
        confirmShare,
        confirmRemove: (who: string) => `Stop sharing with ${who}?`,
      });
      await screen.findByRole("combobox", { name: "Access for Grace" });
      await user.click(button("Share"));
      expect(screen.getByText("Heidi new viewer?")).toBeTruthy();
      await user.click(button("Remove access for Grace"));
      expect(screen.getByText("Stop sharing with Grace?")).toBeTruthy();
      expect(screen.queryByText("Heidi new viewer?")).toBeNull();
    });
  });

  it("says_when_the_household_gives_more", async () => {
    panel(
      listing([
        { ...share, role: "viewer" },
        { ...forAll, role: "contributor" },
      ]),
      ALBUM,
    );

    expect(
      await screen.findByText(
        "Can view and add through “Everyone in the household”",
      ),
    ).toBeTruthy();
  });

  it("everyone_is_listed_after_the_people", async () => {
    panel(
      listing([
        { ...forAll, role: "viewer" },
        { ...share, role: "viewer" },
      ]),
      ALBUM,
    );

    await screen.findByRole("combobox", { name: "Access for Grace" });
    const rows = screen
      .getAllByRole("listitem")
      .map((row) => row.textContent.trim());
    expect(rows[0]).toContain("Grace");
    expect(rows[1]).toContain("Everyone in the household");
  });

  it("says_nothing_when_the_household_gives_no_more_or_leaves_the_person_out", async () => {
    panel(
      {
        ...listing([
          { ...share, role: "contributor" },
          { ...share, id: `${share.id}2`, subject: HEIDI, role: "viewer" },
          { ...forAll, role: "contributor" },
        ]),
        "GET /api/v1/household/members": {
          items: [
            { id: GRACE, display_name: "Grace", role: "member" },
            { id: HEIDI, display_name: "Heidi", role: "guest" },
          ],
          next_cursor: null,
        },
      },
      ALBUM,
    );

    await screen.findByRole("combobox", { name: "Access for Heidi" });
    expect(screen.queryByText(/through “Everyone/)).toBeNull();
  });

  it("the_next_person_starts_at_looking_only", async () => {
    const user = userEvent.setup();
    const sent: unknown[] = [];
    panel(
      {
        ...listing([]),
        "POST /api/v1/shares": async (request: Request) => {
          sent.push(await request.json());
          return Response.json(share, { status: 201 });
        },
      },
      ALBUM,
    );
    const access = await screen.findByRole("combobox", { name: "Access" });
    expect(access.textContent).toContain("Can view");
    await user.click(access);
    await user.click(screen.getByRole("option", { name: "Can view and add" }));
    await user.click(screen.getByRole("button", { name: "Share" }));

    await waitFor(() => {
      expect(access.textContent).not.toContain("add");
    });
    expect(sent).toEqual([
      { object: OBJECT, subject: GRACE, role: "contributor" },
    ]);
  });

  it("a_role_is_only_read_unless_changing_it_is_asked_for", async () => {
    panel({});

    expect(await screen.findByText("Can edit")).toBeTruthy();
    expect(screen.queryByRole("combobox", { name: /Access for/ })).toBeNull();
  });

  it("the_album_panel_has_no_axe_violations", async () => {
    panel(
      listing([
        { ...share, role: "viewer" },
        { ...forAll, role: "contributor" },
      ]),
      ALBUM,
    );
    await screen.findByRole("combobox", { name: "Access for Grace" });
    expect(await axeViolations(document.body)).toEqual([]);
  });

  it("has_no_axe_violations", async () => {
    const { container } = render(SharePanel, {
      ctx: createTestContext({
        api: { "POST /api/v1/authz/check": { allowed: false } },
      }),
      object: OBJECT,
      formats,
    });
    await screen.findByText(/Only people who can share/);
    expect(await axeViolations(container)).toEqual([]);
  });
});
