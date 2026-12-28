import "@stube/tokens/tokens.css";
import { mount } from "@stube/system/admin";
import { createTestContext } from "@stube/sdk/testing";
import { expect, it } from "vitest";
import { page } from "vitest/browser";
import { createApi } from "../../src/context/api.ts";

const LINK = "https://home.example/invite/abc123";

/**
 * Admin over the shell's own request code: the module test context has no step-up. `answer` says
 * what the person does in the "Confirm it's you" dialog.
 */
function openInvitations(answer: () => boolean) {
  const sent: unknown[] = [];
  const asked: string[] = [];
  let fresh = false;
  const server = (path: string, init: RequestInit = {}) => {
    if (init.method !== "POST")
      return Promise.resolve(Response.json({ items: [], next_cursor: null }));
    const body = JSON.parse(init.body as string) as { role: string };
    if (body.role === "admin" && !fresh)
      return Promise.resolve(
        Response.json(
          {
            type: "urn:stube:problem:step-up-required",
            title: "Recent authentication required",
          },
          {
            status: 401,
            headers: { "content-type": "application/problem+json" },
          },
        ),
      );
    sent.push([path, body]);
    return Promise.resolve(
      Response.json(
        { id: "i1", expires_at: "2027-01-04T08:00:00Z", url: LINK },
        { status: 201 },
      ),
    );
  };
  const ctx = createTestContext({
    module: { id: "system:admin", version: "0.0.0" },
    route: "/invitations",
    session: { role: "owner" },
  });
  Object.assign(ctx, {
    api: createApi({
      origin: "https://stube.test",
      fetch: server,
      csrfToken: () => "csrf",
      newKey: () => `"${crypto.randomUUID()}"`,
      reauth: (purpose) => {
        asked.push(purpose);
        fresh = answer();
        return Promise.resolve(fresh);
      },
      moduleIds: () => [],
    }),
  });
  const el = document.createElement("div");
  document.body.replaceChildren(el);
  return { handle: mount(el, ctx), sent, asked };
}

async function createAdminLink() {
  await page.getByRole("combobox", { name: "Role" }).click();
  await page.getByRole("option", { name: "Admin" }).click();
  await page.getByRole("button", { name: "Create link" }).click();
}

it("an_admin_invitation_asks_for_a_sign_in_and_then_shows_the_link", async () => {
  const { handle, sent, asked } = openInvitations(() => true);
  try {
    await createAdminLink();
    await expect
      .element(page.getByRole("textbox", { name: "Invitation link" }))
      .toHaveValue(LINK);
    expect(asked).toEqual(["step_up"]);
    expect(sent).toEqual([
      ["/api/v1/household/invitations", { role: "admin", expires_in_days: 7 }],
    ]);
  } finally {
    await handle.unmount();
  }
});

it("a_cancelled_sign_in_keeps_the_form_and_can_be_tried_again", async () => {
  let answer = false;
  const { handle, sent } = openInvitations(() => answer);
  try {
    await createAdminLink();
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent("Recent authentication required");
    expect(sent).toEqual([]);
    await expect
      .element(page.getByRole("combobox", { name: "Role" }))
      .toHaveTextContent("Admin");
    answer = true;
    await page.getByRole("button", { name: "Create link" }).click();
    await expect
      .element(page.getByRole("textbox", { name: "Invitation link" }))
      .toHaveValue(LINK);
  } finally {
    await handle.unmount();
  }
});

it("a_member_invitation_asks_for_nothing", async () => {
  const { handle, sent, asked } = openInvitations(() => false);
  try {
    await page.getByRole("button", { name: "Create link" }).click();
    await expect
      .element(page.getByRole("textbox", { name: "Invitation link" }))
      .toHaveValue(LINK);
    expect(asked).toEqual([]);
    expect(sent).toHaveLength(1);
  } finally {
    await handle.unmount();
  }
});
