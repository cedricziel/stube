import { createTestContext } from "@stube/sdk/testing";
import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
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

function panel(
  api: Record<string, unknown>,
  props: Record<string, unknown> = {},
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
  render(SharePanel, { ctx, object: OBJECT, formats, ...props });
  return ctx;
}

describe("SharePanel", () => {
  it("lists_who_has_access_and_removes_one", async () => {
    const user = userEvent.setup();
    const ctx = panel({
      [`DELETE /api/v1/shares/${SHARE}`]: new Response(null, { status: 204 }),
    });

    expect(await screen.findByText("Can edit")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Remove access" }));

    expect(ctx.calls.api).toContain(`DELETE /api/v1/shares/${SHARE}`);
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

    const person = await screen.findByRole("combobox", { name: "Person" });
    expect(person.textContent).toContain("Everyone in the household");
    expect(
      screen.getByText(
        "“Everyone in the household” includes people who join the household later.",
      ),
    ).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Create link" })).toBeNull();
    expect(screen.queryByRole("combobox", { name: "Access" })).toBeNull();

    await user.click(screen.getByRole("button", { name: "Share" }));

    expect(sent).toEqual({
      object: OBJECT,
      subject: ctx.session.householdId,
      role: "viewer",
      audience: "members",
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
