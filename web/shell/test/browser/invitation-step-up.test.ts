import "@stube/tokens/tokens.css";
import { expect, it } from "vitest";
import { page } from "vitest/browser";
import { openAdminWithStepUp } from "./step-up.ts";

const LINK = "https://home.example/invite/abc123";

const openInvitations = (answer: () => boolean) =>
  openAdminWithStepUp({
    route: "/invitations",
    needsStepUp: ({ role }) => role === "admin",
    answer,
    reply: (method) =>
      method === "GET"
        ? Response.json({ items: [], next_cursor: null })
        : Response.json(
            { id: "i1", expires_at: "2027-01-04T08:00:00Z", url: LINK },
            { status: 201 },
          ),
  });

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
    await (await handle).unmount();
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
    await (await handle).unmount();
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
    await (await handle).unmount();
  }
});
