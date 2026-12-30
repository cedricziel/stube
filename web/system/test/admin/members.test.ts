import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, members, openAdmin, problem } from "./fixtures.ts";

const ADA = members.items[2]?.id ?? "";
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
    expect(dialog.textContent).toContain(
      "Unless they join again, their private calendar, any calendars that only they can see, their private contacts and their private task list are deleted after 30 days. Any calendars that they share stay for the people who can see them.",
    );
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
        "GET /api/v1/household": { id: "h", name: "Home" },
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

  const SIGN_OUT = `POST /api/v1/household/members/${ADA}/sign-out`;
  const signOut = async (user: ReturnType<typeof userEvent.setup>) => {
    await user.click(
      (await row("Ada Lovelace")).getByRole("button", {
        name: "Sign out Ada Lovelace",
      }),
    );
    return within(screen.getByRole("dialog"));
  };

  it("sign_out_names_the_person_and_what_ends", async () => {
    const user = userEvent.setup();
    const bodies: unknown[] = [];
    const { ctx } = openAdmin({
      route: "/members",
      api: {
        "GET /api/v1/household/members": members,
        "GET /api/v1/household": { id: "h", name: "Ziel" },
        [SIGN_OUT]: async (r: Request) => {
          bodies.push(await r.json());
          return json(undefined, 204);
        },
      },
    });
    const dialog = await signOut(user);
    expect(
      dialog.getByRole("heading", { name: "Sign out Ada Lovelace?" }),
    ).toBeTruthy();
    expect(screen.getByRole("dialog").textContent).toContain(
      "Browsers, apps and connected devices such as phone backup lose access to Ziel until Ada Lovelace signs in again. Other households are not affected.",
    );
    expect(
      dialog.getByRole<HTMLInputElement>("checkbox", {
        name: "Also revoke app passwords and access tokens for Ziel",
      }).checked,
    ).toBe(false);
    expect(ctx.calls.api).not.toContain(SIGN_OUT);

    await user.click(dialog.getByRole("button", { name: "Sign out" }));
    await vi.waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(bodies).toEqual([{ revoke_app_credentials: false }]);
    expect(ctx.calls.toast.map((t) => t.message)).toEqual([
      "Ada Lovelace was signed out.",
    ]);
    expect(screen.getByText("Ada Lovelace")).toBeTruthy();
  });

  it("sign_out_revokes_credentials_only_when_chosen", async () => {
    const user = userEvent.setup();
    const bodies: unknown[] = [];
    openAdmin({
      route: "/members",
      api: {
        "GET /api/v1/household/members": members,
        "GET /api/v1/household": { id: "h", name: "Ziel" },
        [SIGN_OUT]: async (r: Request) => {
          bodies.push(await r.json());
          return json(undefined, 204);
        },
      },
    });
    let dialog = await signOut(user);
    await user.click(dialog.getByRole("checkbox"));
    await user.click(dialog.getByRole("button", { name: "Cancel" }));
    // The choice belongs to one confirmation.
    dialog = await signOut(user);
    expect(dialog.getByRole<HTMLInputElement>("checkbox").checked).toBe(false);
    await user.click(dialog.getByRole("checkbox"));
    await user.click(dialog.getByRole("button", { name: "Sign out" }));
    await vi.waitFor(() => {
      expect(bodies).toEqual([{ revoke_app_credentials: true }]);
    });
  });

  it("refused_sign_out_stays_open_with_the_reason", async () => {
    const user = userEvent.setup();
    const { ctx } = openAdmin({
      route: "/members",
      api: {
        "GET /api/v1/household/members": members,
        "GET /api/v1/household": { id: "h", name: "Ziel" },
        [SIGN_OUT]: problem(409, "urn:stube:problem:conflict", "Conflict", {
          detail: "a service account never signs in",
        }),
      },
    });
    const dialog = await signOut(user);
    await user.click(dialog.getByRole("button", { name: "Sign out" }));
    expect((await dialog.findByRole("alert")).textContent).toContain(
      "a service account never signs in",
    );
    expect(ctx.calls.toast).toEqual([]);
  });

  it("members_load_without_the_household_name", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/members",
      api: {
        "GET /api/v1/household/members": members,
        "GET /api/v1/household": problem(
          503,
          "urn:stube:problem:not-ready",
          "Not ready",
        ),
      },
    });
    await signOut(user);
    expect(screen.getByRole("dialog").textContent).toContain(
      "lose access to this household until",
    );
  });

  it("service_account_offers_no_sign_out", async () => {
    openAdmin({
      route: "/members",
      api: {
        "GET /api/v1/household/members": {
          ...members,
          items: members.items.map((m) =>
            m.username === "ada" ? { ...m, kind: "service" } : m,
          ),
        },
      },
    });
    const ada = await row("Ada Lovelace");
    expect(
      ada.getByRole("button", { name: "Remove Ada Lovelace" }),
    ).toBeTruthy();
    expect(
      ada.queryByRole("button", { name: "Sign out Ada Lovelace" }),
    ).toBeNull();
  });

  it("sign_out_axe_clean", async () => {
    const { el } = openAdmin({
      route: "/members",
      api: {
        "GET /api/v1/household/members": members,
        "GET /api/v1/household": { id: "h", name: "Ziel" },
      },
    });
    await signOut(userEvent.setup());
    expect(await axeViolations(el)).toEqual([]);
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
