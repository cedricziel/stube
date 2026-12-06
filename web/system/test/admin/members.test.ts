import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, members, openAdmin, problem } from "./fixtures.ts";

const ADA = encodeURIComponent(members.items[2]?.id ?? "");
const row = async (name: string) => {
  const li = (await screen.findByText(name)).closest("li");
  if (!li) throw new Error(`no row for ${name}`);
  return within(li);
};
const optionLabels = () =>
  screen.getAllByRole("option").map((o) => o.textContent.trim());

describe("Admin: members", () => {
  it("admin_cannot_offer_owner_role", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/members",
      api: { "GET /api/v1/household/members": members },
    });
    await user.click(
      (await row("Ada Lovelace")).getByRole("combobox", {
        name: "Role of Ada Lovelace",
      }),
    );
    expect(optionLabels()).toEqual(["Member", "Guest"]);
    // Owners and the admin's own membership are beyond an admin's reach.
    for (const name of ["Grace Hopper", "Test User"]) {
      const r = await row(name);
      expect(r.queryByRole("combobox")).toBeNull();
      expect(r.queryByRole("button")).toBeNull();
    }
  });

  it("owner_offers_every_role", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/members",
      session: { role: "owner" },
      api: { "GET /api/v1/household/members": members },
    });
    await user.click(
      (await row("Grace Hopper")).getByRole("combobox", {
        name: "Role of Grace Hopper",
      }),
    );
    expect(optionLabels()).toEqual(["Owner", "Admin", "Member", "Guest"]);
  });

  it("role_change_patches_the_membership", async () => {
    const user = userEvent.setup();
    const { ctx } = openAdmin({
      route: "/members",
      api: {
        "GET /api/v1/household/members": members,
        [`PATCH /api/v1/household/members/${ADA}`]: async (r: Request) =>
          json({ ...members.items[2], ...(await r.json()) }),
      },
    });
    const ada = await row("Ada Lovelace");
    await user.click(
      ada.getByRole("combobox", { name: "Role of Ada Lovelace" }),
    );
    await user.click(screen.getByRole("option", { name: "Guest" }));
    expect(ctx.calls.api).toContain(`PATCH /api/v1/household/members/${ADA}`);
    expect(ctx.calls.toast.map((t) => t.message)).toEqual([
      "Ada Lovelace's role is now Guest.",
    ]);
  });

  it("role_select_disabled_while_saving", async () => {
    const user = userEvent.setup();
    let answer: (r: Response) => void = () => undefined;
    openAdmin({
      route: "/members",
      api: {
        "GET /api/v1/household/members": members,
        [`PATCH /api/v1/household/members/${ADA}`]: () =>
          new Promise<Response>((resolve) => (answer = resolve)),
      },
    });
    const role = (await row("Ada Lovelace")).getByRole("combobox", {
      name: "Role of Ada Lovelace",
    });
    await user.click(role);
    await user.click(screen.getByRole("option", { name: "Guest" }));
    expect(role.getAttribute("aria-disabled")).toBe("true");
    answer(json({ ...members.items[2], role: "guest" }));
    await vi.waitFor(() => {
      expect(role.getAttribute("aria-disabled")).toBeNull();
    });
  });

  it("finished_removal_keeps_a_newer_confirmation", async () => {
    const user = userEvent.setup();
    let answer: (r: Response) => void = () => undefined;
    openAdmin({
      route: "/members",
      session: { role: "owner" },
      api: {
        "GET /api/v1/household/members": members,
        [`DELETE /api/v1/household/members/${ADA}`]: () =>
          new Promise<Response>((resolve) => (answer = resolve)),
      },
    });
    await user.click(
      (await row("Ada Lovelace")).getByRole("button", {
        name: "Remove Ada Lovelace",
      }),
    );
    const dialog = screen.getByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "Remove" }));
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await user.click(
      (await row("Grace Hopper")).getByRole("button", {
        name: "Remove Grace Hopper",
      }),
    );
    answer(json(undefined, 204));
    await vi.waitFor(() => {
      expect(screen.queryByText("Ada Lovelace")).toBeNull();
    });
    expect(screen.getByRole("dialog").textContent).toContain("Grace Hopper");
  });

  it("refused_role_change_shows_problem_and_keeps_role", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/members",
      api: {
        "GET /api/v1/household/members": members,
        [`PATCH /api/v1/household/members/${ADA}`]: problem(
          409,
          "urn:stube:problem:conflict",
          "The household needs an owner",
        ),
      },
    });
    const ada = await row("Ada Lovelace");
    const role = ada.getByRole("combobox", { name: "Role of Ada Lovelace" });
    await user.click(role);
    await user.click(screen.getByRole("option", { name: "Guest" }));
    expect((await screen.findByRole("alert")).textContent).toContain(
      "The household needs an owner",
    );
    expect(role.textContent).toContain("Member");
  });

  it("removal_needs_confirmation", async () => {
    const user = userEvent.setup();
    const { ctx } = openAdmin({
      route: "/members",
      api: {
        "GET /api/v1/household/members": members,
        [`DELETE /api/v1/household/members/${ADA}`]: json(undefined, 204),
      },
    });
    await user.click(
      (await row("Ada Lovelace")).getByRole("button", {
        name: "Remove Ada Lovelace",
      }),
    );
    expect(ctx.calls.api).not.toContain(
      `DELETE /api/v1/household/members/${ADA}`,
    );
    await user.click(
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "Remove",
      }),
    );
    expect(ctx.calls.api).toContain(`DELETE /api/v1/household/members/${ADA}`);
    expect(screen.queryByText("Ada Lovelace")).toBeNull();
  });

  it("axe_clean", async () => {
    const { el } = openAdmin({
      route: "/members",
      api: { "GET /api/v1/household/members": members },
    });
    await screen.findByText("Ada Lovelace");
    expect(await axeViolations(el)).toEqual([]);
  });
});
