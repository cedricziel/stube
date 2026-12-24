import type { ObjectRef } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { render, screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { SharePanel } from "../src/index.ts";
import { axeViolations } from "./axe.ts";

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
      "GET /api/v1/household/members?limit=200": {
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
    await user.click(screen.getByRole("button", { name: "Remove access" }));

    expect(ctx.calls.api).toContain(`DELETE /api/v1/shares/${share.id}`);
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
        "GET /api/v1/household/members?limit=200": () => members,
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
        "GET /api/v1/household/members?limit=200": {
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
        "GET /api/v1/household/members?limit=200": {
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
    await user.click(screen.getByRole("button", { name: "Remove access" }));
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
