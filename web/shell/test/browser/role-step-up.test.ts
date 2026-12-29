import "@stube/tokens/tokens.css";
import { expect, it } from "vitest";
import { page } from "vitest/browser";
import { openAdminWithStepUp } from "./step-up.ts";

const ADA = {
  id: "stube:core:account:0190aa00-0000-7000-8000-000000000001",
  kind: "person",
  username: "ada",
  display_name: "Ada Example",
  email: null,
  role: "member",
};
const PATH = `/api/v1/household/members/${encodeURIComponent(ADA.id)}`;

const openMembers = (answer: () => boolean) =>
  openAdminWithStepUp({
    route: "/members",
    needsStepUp: ({ role }) => role === "owner" || role === "admin",
    answer,
    reply: (method) =>
      Response.json(
        method === "GET" ? { items: [ADA], next_cursor: null } : ADA,
      ),
  });

const role = () => page.getByRole("combobox", { name: "Role of Ada Example" });

async function choose(name: string) {
  await role().click();
  await page.getByRole("option", { name }).click();
}

it("a_promotion_asks_for_a_sign_in_and_then_changes_the_role", async () => {
  const { handle, sent, asked } = openMembers(() => true);
  try {
    await choose("Owner");
    await expect.poll(() => sent).toEqual([[PATH, { role: "owner" }]]);
    await expect.element(role()).toHaveTextContent("Owner");
    expect(asked).toEqual(["step_up"]);
  } finally {
    await (await handle).unmount();
  }
});

it("a_cancelled_sign_in_keeps_the_role_and_can_be_tried_again", async () => {
  let answer = false;
  const { handle, sent } = openMembers(() => answer);
  try {
    await choose("Admin");
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent("Recent authentication required");
    await expect.element(role()).toHaveTextContent("Member");
    expect(sent).toEqual([]);
    answer = true;
    await choose("Admin");
    await expect.element(role()).toHaveTextContent("Admin");
    await expect.poll(() => sent).toEqual([[PATH, { role: "admin" }]]);
  } finally {
    await (await handle).unmount();
  }
});

it("a_change_to_guest_asks_for_nothing", async () => {
  const { handle, sent, asked } = openMembers(() => false);
  try {
    await choose("Guest");
    await expect.poll(() => sent).toEqual([[PATH, { role: "guest" }]]);
    expect(asked).toEqual([]);
  } finally {
    await (await handle).unmount();
  }
});
