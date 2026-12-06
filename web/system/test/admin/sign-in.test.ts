import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, openAdmin, problem } from "./fixtures.ts";

const google = { id: "idp-google", display_name: "Google" };
const domainRule = {
  id: "rule-1",
  provider_id: google.id,
  match_kind: "email_domain",
  claim: null,
  value: "family.example",
  role: "member",
  status: "active",
};
const claimRule = {
  id: "rule-2",
  provider_id: google.id,
  match_kind: "claim",
  claim: "groups",
  value: "cousins",
  role: "guest",
  status: "pending",
};
const rules = { items: [domainRule, claimRule], providers: [google] };
const recoveries = {
  items: [
    {
      id: "rec-1",
      account: { id: "stube:core:account:a", display_name: "Ada Lovelace" },
      issued_by: { id: "stube:core:account:r", display_name: "Root Admin" },
      issued_at: "2026-11-30T09:15:00Z",
      used_at: "2026-11-30T10:00:00Z",
    },
  ],
};
const api = {
  "GET /api/v1/household/join-rules": rules,
  "GET /api/v1/household/audit/recoveries": recoveries,
};

/** Answers a rule creation as the server would, keeping each body sent. */
const create = (bodies: unknown[]) => async (r: Request) => {
  const body = (await r.json()) as Record<string, unknown>;
  bodies.push(body);
  return json({ ...body, id: "rule-3", status: "pending" }, 201);
};

const rulesList = async () =>
  within(await screen.findByRole("list", { name: "Join rules" }));

describe("Admin: sign-in", () => {
  it("lists_rules_with_status", async () => {
    openAdmin({ route: "/sign-in", api });
    const list = await rulesList();
    const [domain, claim] = list.getAllByRole("listitem");
    expect(domain?.textContent).toContain("Verified email at family.example");
    expect(domain?.textContent).toContain("Google · joins as Member");
    expect(domain?.textContent).toContain("Active");
    expect(claim?.textContent).toContain("Claim groups is cousins");
    expect(claim?.textContent).toContain("Waiting for an instance admin");
  });

  it("new_rule_is_pending", async () => {
    const user = userEvent.setup();
    const bodies: unknown[] = [];
    const { ctx } = openAdmin({
      route: "/sign-in",
      api: {
        ...api,
        "POST /api/v1/household/join-rules": create(bodies),
      },
    });
    await rulesList();
    await user.type(
      screen.getByRole("textbox", { name: "Email domain" }),
      "kids.example",
    );
    await user.click(screen.getByRole("button", { name: "Add rule" }));
    expect(
      (await rulesList()).getByText("Verified email at kids.example"),
    ).toBeTruthy();
    expect(bodies).toEqual([
      {
        provider_id: google.id,
        match_kind: "email_domain",
        value: "kids.example",
        role: "member",
      },
    ]);
    expect(ctx.calls.toast.map((t) => t.message)).toEqual([
      "Rule added. It admits nobody until an instance admin approves it.",
    ]);
  });

  it("claim_rule_sends_claim_name", async () => {
    const user = userEvent.setup();
    const bodies: unknown[] = [];
    openAdmin({
      route: "/sign-in",
      api: {
        ...api,
        "POST /api/v1/household/join-rules": create(bodies),
      },
    });
    await rulesList();
    await user.click(screen.getByRole("combobox", { name: "Match" }));
    await user.click(screen.getByRole("option", { name: "Claim" }));
    await user.type(screen.getByRole("textbox", { name: "Claim" }), "groups");
    await user.type(screen.getByRole("textbox", { name: "Value" }), "family");
    await user.click(screen.getByRole("combobox", { name: "Joins as" }));
    await user.click(screen.getByRole("option", { name: "Guest" }));
    await user.click(screen.getByRole("button", { name: "Add rule" }));
    await (await rulesList()).findByText("Claim groups is family");
    expect(bodies).toEqual([
      {
        provider_id: google.id,
        match_kind: "claim",
        claim: "groups",
        value: "family",
        role: "guest",
      },
    ]);
  });

  it("validation_problem_shows_on_field", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/sign-in",
      api: {
        ...api,
        "POST /api/v1/household/join-rules": problem(
          400,
          "urn:stube:problem:validation",
          "The rule is not valid",
          { errors: [{ pointer: "/value", detail: "Not a domain name" }] },
        ),
      },
    });
    await rulesList();
    const field = screen.getByRole("textbox", { name: "Email domain" });
    await user.type(field, "not a domain");
    await user.click(screen.getByRole("button", { name: "Add rule" }));
    expect(await screen.findByText("Not a domain name")).toBeTruthy();
    expect(field.getAttribute("aria-invalid")).toBe("true");
    expect((await rulesList()).getAllByRole("listitem")).toHaveLength(2);
  });

  it("unshown_field_error_shows_its_detail", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/sign-in",
      api: {
        ...api,
        "POST /api/v1/household/join-rules": problem(
          400,
          "urn:stube:problem:validation",
          "Validation failed",
          {
            errors: [
              { pointer: "/provider_id", detail: "Not trusted for joining" },
            ],
          },
        ),
      },
    });
    await rulesList();
    await user.type(
      screen.getByRole("textbox", { name: "Email domain" }),
      "kids.example",
    );
    await user.click(screen.getByRole("button", { name: "Add rule" }));
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Not trusted for joining",
    );
  });

  it("retried_rule_reuses_idempotency_key", async () => {
    const user = userEvent.setup();
    const keys: (string | null)[] = [];
    const bodies: unknown[] = [];
    openAdmin({
      route: "/sign-in",
      api: {
        ...api,
        "POST /api/v1/household/join-rules": (r: Request) => {
          keys.push(r.headers.get("Idempotency-Key"));
          if (keys.length === 1) throw new TypeError("Failed to fetch");
          return create(bodies)(r);
        },
      },
    });
    await rulesList();
    await user.type(
      screen.getByRole("textbox", { name: "Email domain" }),
      "kids.example",
    );
    const add = screen.getByRole("button", { name: "Add rule" });
    await user.click(add);
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Stube could not be reached",
    );
    await user.click(add);
    await (await rulesList()).findByText("Verified email at kids.example");
    expect(keys).toHaveLength(2);
    expect(keys[0]).toBeTruthy();
    expect(keys[1]).toBe(keys[0]);
  });

  it("no_trusted_provider_hides_form", async () => {
    openAdmin({
      route: "/sign-in",
      api: {
        ...api,
        "GET /api/v1/household/join-rules": { items: [], providers: [] },
      },
    });
    expect(
      await screen.findByText(
        "No sign-in provider is trusted for joining households. An instance admin can trust one.",
      ),
    ).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Add rule" })).toBeNull();
  });

  it("removing_rule_deletes_it", async () => {
    const user = userEvent.setup();
    const { ctx } = openAdmin({
      route: "/sign-in",
      api: {
        ...api,
        "DELETE /api/v1/household/join-rules/rule-2": json(undefined, 204),
      },
    });
    const list = await rulesList();
    await user.click(
      list.getByRole("button", { name: "Remove rule Claim groups is cousins" }),
    );
    await vi.waitFor(() => {
      expect(list.queryByText("Claim groups is cousins")).toBeNull();
    });
    expect(ctx.calls.api).toContain(
      "DELETE /api/v1/household/join-rules/rule-2",
    );
  });

  it("recovery_audit_names_admin_account_and_time", async () => {
    openAdmin({ route: "/sign-in", api });
    const audit = within(
      await screen.findByRole("list", { name: "Recovery links" }),
    );
    const [entry] = audit.getAllByRole("listitem");
    expect(entry?.textContent).toContain(
      "Root Admin issued a recovery link for Ada Lovelace",
    );
    expect(entry?.textContent).toContain("Nov 30, 2026");
    expect(entry?.textContent).toContain("Used");
  });

  it("recovery_by_deleted_account_still_listed", async () => {
    openAdmin({
      route: "/sign-in",
      api: {
        ...api,
        "GET /api/v1/household/audit/recoveries": {
          items: [{ ...recoveries.items[0], issued_by: null, used_at: null }],
        },
      },
    });
    const audit = within(
      await screen.findByRole("list", { name: "Recovery links" }),
    );
    expect(
      audit.getByText(/A deleted account issued a recovery link for Ada/),
    ).toBeTruthy();
    expect(audit.getByText(/Not used/)).toBeTruthy();
  });

  it("empty_recovery_audit_says_so", async () => {
    openAdmin({
      route: "/sign-in",
      api: { ...api, "GET /api/v1/household/audit/recoveries": { items: [] } },
    });
    expect(
      await screen.findByText(
        "No recovery link was issued for a member of this household.",
      ),
    ).toBeTruthy();
  });

  it("axe_clean", async () => {
    const { el } = openAdmin({ route: "/sign-in", api });
    await rulesList();
    await screen.findByRole("list", { name: "Recovery links" });
    expect(await axeViolations(el)).toEqual([]);
  });
});
