import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, openAdmin, problem, SELF } from "./fixtures.ts";

const ADA = "stube:core:account:00000000-0000-7000-8000-00000000000b";
const BO = "stube:core:account:00000000-0000-7000-8000-00000000000c";
const URL_ = "https://home.example/recover/s3cret-token";
const EXPIRES = "2026-12-27T15:00:00Z";
const LINK = `/api/v1/admin/accounts/${encodeURIComponent(ADA)}/recovery-link`;

const person = (id: string, name: string, more: object = {}) => ({
  id,
  username: name.toLowerCase().split(" ")[0],
  display_name: name,
  status: "active",
  instance_admin: false,
  recovery_link_expires_at: null,
  ...more,
});

const api = (ada: object = {}, self: object = {}) => ({
  "GET /api/v1/me": { instance_admin: true },
  "GET /api/v1/household/join-rules": { items: [], providers: [] },
  "GET /api/v1/household/audit/recoveries": { items: [] },
  "GET /api/v1/system/backup": { backup: null, alert: null },
  "GET /api/v1/admin/accounts": {
    items: [
      person(SELF, "Test User", { instance_admin: true, ...self }),
      person(BO, "Bo Builder"),
      person(ADA, "Ada Lovelace", ada),
      person("stube:core:account:x", "Gone Person", { status: "disabled" }),
    ],
    next_cursor: null,
  },
  [`POST ${LINK}`]: () => json({ url: URL_, expires_at: EXPIRES }, 201),
});

type User = ReturnType<typeof userEvent.setup>;

const choose = async (user: User) => {
  await user.click(
    await screen.findByRole("button", { name: "Choose a person" }),
  );
  return within(await screen.findByRole("list", { name: "People" }));
};

const ask = async (user: User) => {
  await user.click(
    (await choose(user)).getByRole("button", {
      name: "Make a recovery link for Ada Lovelace",
    }),
  );
  return within(
    screen.getByRole("dialog", {
      name: "Make a recovery link for Ada Lovelace?",
    }),
  );
};

describe("Admin: recovery links", () => {
  it("only_instance_admins_see_it", async () => {
    openAdmin({
      route: "/sign-in",
      api: { ...api(), "GET /api/v1/me": { instance_admin: false } },
    });
    await screen.findByText("No rules yet: the household is invite-only.");
    expect(screen.queryByText("Let someone back in")).toBeNull();
  });

  it("names_the_person_and_shows_the_link_once", async () => {
    const user = userEvent.setup();
    const { ctx } = openAdmin({ route: "/sign-in", api: api() });
    const question = await ask(user);
    expect(
      question.getByText(/can take over the account ada, with everything/),
    ).toBeTruthy();
    expect(
      question.getByText(/ends Ada Lovelace's sign-ins in browsers/),
    ).toBeTruthy();
    const stays = question.getByText(/keep working/).textContent;
    for (const kept of [
      "passkeys",
      "password",
      "recovery codes",
      "app passwords",
      "access tokens",
      "linked sign-ins",
    ]) {
      expect(stays).toContain(kept);
    }
    expect(ctx.calls.api).not.toContain(`POST ${LINK}`);

    await user.click(question.getByRole("button", { name: "Make link" }));
    const field = await screen.findByRole<HTMLInputElement>("textbox", {
      name: "Recovery link",
    });
    expect(field.value).toBe(URL_);
    expect(document.activeElement).toBe(field);

    await user.click(screen.getByRole("button", { name: "Done" }));
    expect(screen.queryByDisplayValue(URL_)).toBeNull();
    expect(document.body.innerHTML).not.toContain("s3cret-token");
    expect(await screen.findByText(/A link works until/)).toBeTruthy();
    // The household's own list shows the new entry.
    const audits = ctx.calls.api.filter((c) => c.endsWith("audit/recoveries"));
    expect(audits).toHaveLength(2);
  });

  it("cancel_makes_no_link", async () => {
    const user = userEvent.setup();
    const { ctx } = openAdmin({ route: "/sign-in", api: api() });
    const question = await ask(user);
    await user.click(question.getByRole("button", { name: "Cancel" }));
    expect(ctx.calls.api).not.toContain(`POST ${LINK}`);
  });

  it("refusal_stays_in_the_dialog", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/sign-in",
      api: {
        ...api(),
        [`POST ${LINK}`]: () =>
          problem(401, "urn:stube:problem:step-up-required", "Sign in again"),
      },
    });
    const question = await ask(user);
    await user.click(question.getByRole("button", { name: "Make link" }));
    expect((await question.findByRole("alert")).textContent).toBe(
      "Sign in again",
    );
  });

  it("late_refusal_stays_out_of_another_persons_dialog", async () => {
    const user = userEvent.setup();
    let refuse!: (response: Response) => void;
    openAdmin({
      route: "/sign-in",
      api: {
        ...api(),
        [`POST ${LINK}`]: () =>
          new Promise<Response>((resolve) => {
            refuse = resolve;
          }),
      },
    });
    const question = await ask(user);
    await user.click(question.getByRole("button", { name: "Make link" }));
    await user.click(question.getByRole("button", { name: "Cancel" }));
    await user.click(
      screen.getByRole("button", {
        name: "Make a recovery link for Bo Builder",
      }),
    );
    const other = within(
      screen.getByRole("dialog", {
        name: "Make a recovery link for Bo Builder?",
      }),
    );
    refuse(problem(409, "urn:stube:problem:conflict", "Conflict"));
    // The button is free again once Ada's answer was handled.
    await vi.waitFor(() => {
      expect(
        other
          .getByRole("button", { name: "Make link" })
          .getAttribute("aria-busy"),
      ).not.toBe("true");
    });
    expect(other.queryByRole("alert")).toBeNull();
  });

  it("administrators_and_disabled_people_get_no_link_here", async () => {
    const user = userEvent.setup();
    // The server refuses to revoke an administrator's link, so nothing offers it.
    openAdmin({
      route: "/sign-in",
      api: api({}, { recovery_link_expires_at: EXPIRES }),
    });
    const list = await choose(user);
    expect(
      list.queryByRole("button", { name: "Revoke the link for Test User" }),
    ).toBeNull();
    expect(list.queryByText("Gone Person")).toBeNull();
    expect(
      list.getByText("Runs this server. Make their link on the server itself."),
    ).toBeTruthy();
    expect(
      list.queryByRole("button", {
        name: "Make a recovery link for Test User",
      }),
    ).toBeNull();
  });

  it("revokes_a_waiting_link", async () => {
    const user = userEvent.setup();
    const { ctx } = openAdmin({
      route: "/sign-in",
      api: {
        ...api({ recovery_link_expires_at: EXPIRES }),
        [`DELETE ${LINK}`]: () => new Response(null, { status: 204 }),
      },
    });
    const list = await choose(user);
    const button = { name: "Revoke the link for Ada Lovelace" };
    await user.click(list.getByRole("button", button));
    await vi.waitFor(() => {
      expect(list.queryByRole("button", button)).toBeNull();
    });
    expect(ctx.calls.toast.map((t) => t.message)).toEqual([
      "Ada Lovelace's recovery link no longer works.",
    ]);
  });

  it("a_link_that_is_gone_says_so", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/sign-in",
      api: {
        ...api({ recovery_link_expires_at: EXPIRES }),
        [`DELETE ${LINK}`]: () =>
          problem(404, "urn:stube:problem:not-found", "Not found", {
            detail: "this person has no unused recovery link",
          }),
      },
    });
    const list = await choose(user);
    await user.click(
      list.getByRole("button", { name: "Revoke the link for Ada Lovelace" }),
    );
    expect((await screen.findByRole("alert")).textContent).toBe(
      "Ada Lovelace: this person has no unused recovery link",
    );
  });

  it("an_instance_admin_without_a_household_role_can_use_it", async () => {
    const user = userEvent.setup();
    openAdmin({ session: { role: "member" }, api: api() });
    expect(
      (await choose(user)).getByText("Ada Lovelace", { exact: true }),
    ).toBeTruthy();
  });

  it("axe_clean", async () => {
    const user = userEvent.setup();
    const { el } = openAdmin({ route: "/sign-in", api: api() });
    await ask(user);
    expect(await axeViolations(el)).toEqual([]);
  });
});
