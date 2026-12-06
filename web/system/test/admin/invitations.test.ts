import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, openAdmin, problem } from "./fixtures.ts";

const pending = {
  id: "i1",
  role: "guest",
  expires_at: "2026-12-10T08:00:00Z",
  max_uses: 1,
  uses: 0,
  created_at: "2026-12-03T08:00:00Z",
};
const URL = "https://stube.example.test/invite/abc123";
// The spec promises only the id, the expiry and the URL.
const created = { id: "i2", expires_at: "2026-12-13T08:00:00Z", url: URL };
const list = { items: [pending], next_cursor: null };

const pendingList = () =>
  screen.getByRole("list", { name: "Pending invitations" });

describe("Admin: invitations", () => {
  it("shows_url_once_and_lists_pending", async () => {
    const user = userEvent.setup();
    const bodies: unknown[] = [];
    const { ctx } = openAdmin({
      route: "/invitations",
      api: {
        "GET /api/v1/household/invitations": list,
        "POST /api/v1/household/invitations": async (r: Request) => {
          bodies.push(await r.json());
          return json(created, 201);
        },
      },
    });
    await screen.findByText("Guest");
    await user.click(screen.getByRole("button", { name: "Create link" }));

    expect(bodies).toEqual([{ role: "member", expires_in_days: 7 }]);
    const link = await screen.findByRole("textbox", {
      name: "Invitation link",
    });
    expect((link as HTMLInputElement).value).toBe(URL);
    const rows = within(pendingList()).getAllByRole("listitem");
    expect(rows).toHaveLength(2);
    expect(rows[0]?.textContent).toContain("Member");
    expect(rows[0]?.textContent.replace(/\s+/g, " ")).toContain("used 0 of 1");

    await user.click(screen.getByRole("button", { name: "Copy link" }));
    expect(await navigator.clipboard.readText()).toBe(URL);
    expect(ctx.calls.toast.map((t) => t.message)).toContain("Link copied.");

    await user.click(screen.getByRole("button", { name: "Done" }));
    expect(
      screen.queryByRole("textbox", { name: "Invitation link" }),
    ).toBeNull();
    expect(screen.queryByText(URL)).toBeNull();
  });

  it("retry_reuses_idempotency_key", async () => {
    const user = userEvent.setup();
    const keys: (string | null)[] = [];
    openAdmin({
      route: "/invitations",
      api: {
        "GET /api/v1/household/invitations": list,
        "POST /api/v1/household/invitations": (r: Request) => {
          keys.push(r.headers.get("Idempotency-Key"));
          if (keys.length === 1) throw new TypeError("Failed to fetch");
          return json({ ...created, id: `i${String(keys.length)}` }, 201);
        },
      },
    });
    await user.click(
      await screen.findByRole("button", { name: "Create link" }),
    );
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Stube could not be reached",
    );
    await user.click(screen.getByRole("button", { name: "Create link" }));
    await screen.findByRole("textbox", { name: "Invitation link" });

    expect(keys).toHaveLength(2);
    expect(keys[0]).toBeTruthy();
    expect(keys[1]).toBe(keys[0]);
    // The next invitation is a new request.
    await user.click(screen.getByRole("button", { name: "Done" }));
    await user.click(screen.getByRole("button", { name: "Create link" }));
    expect(keys[2]).not.toBe(keys[0]);
  });

  it("refused_creation_gets_a_new_key", async () => {
    const user = userEvent.setup();
    const keys: (string | null)[] = [];
    openAdmin({
      route: "/invitations",
      api: {
        "GET /api/v1/household/invitations": list,
        "POST /api/v1/household/invitations": (r: Request) => {
          keys.push(r.headers.get("Idempotency-Key"));
          return problem(429, "urn:stube:problem:rate-limited", "Slow down");
        },
      },
    });
    const create = await screen.findByRole("button", { name: "Create link" });
    await user.click(create);
    await screen.findByRole("alert");
    await user.click(create);
    // The server stores a refusal under its key; only a new key asks again.
    expect(keys).toHaveLength(2);
    expect(keys[1]).not.toBe(keys[0]);
  });

  it("in_flight_conflict_keeps_key", async () => {
    const user = userEvent.setup();
    const keys: (string | null)[] = [];
    openAdmin({
      route: "/invitations",
      api: {
        "GET /api/v1/household/invitations": list,
        "POST /api/v1/household/invitations": (r: Request) => {
          keys.push(r.headers.get("Idempotency-Key"));
          return keys.length === 1
            ? problem(409, "urn:stube:problem:conflict", "Still in progress")
            : json(created, 201);
        },
      },
    });
    const create = await screen.findByRole("button", { name: "Create link" });
    await user.click(create);
    await screen.findByRole("alert");
    await user.click(create);
    expect(keys).toHaveLength(2);
    expect(keys[1]).toBe(keys[0]);
  });

  it("revoking_the_new_invitation_hides_its_link", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/invitations",
      api: {
        "GET /api/v1/household/invitations": list,
        "POST /api/v1/household/invitations": json(created, 201),
        "DELETE /api/v1/household/invitations/i2": json(undefined, 204),
      },
    });
    await user.click(
      await screen.findByRole("button", { name: "Create link" }),
    );
    await screen.findByRole("textbox", { name: "Invitation link" });
    await user.click(
      screen.getByRole("button", { name: /^Revoke Member invitation/ }),
    );
    expect(
      screen.queryByRole("textbox", { name: "Invitation link" }),
    ).toBeNull();
  });

  it("admin_offers_member_and_guest", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/invitations",
      api: { "GET /api/v1/household/invitations": list },
    });
    await user.click(await screen.findByRole("combobox", { name: "Role" }));
    expect(
      screen.getAllByRole("option").map((o) => o.textContent.trim()),
    ).toEqual(["Member", "Guest"]);
  });

  it("revoke_removes_pending", async () => {
    const user = userEvent.setup();
    const { ctx } = openAdmin({
      route: "/invitations",
      api: {
        "GET /api/v1/household/invitations": list,
        "DELETE /api/v1/household/invitations/i1": json(undefined, 204),
      },
    });
    await user.click(
      await screen.findByRole("button", {
        name: "Revoke Guest invitation, expires Dec 10, 2026, 8:00 AM",
      }),
    );
    expect(ctx.calls.api).toContain("DELETE /api/v1/household/invitations/i1");
    expect(screen.queryByRole("button", { name: /Revoke/ })).toBeNull();
    expect(screen.getByText("No pending invitations.")).toBeTruthy();
  });

  it("refused_creation_shows_problem_title", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/invitations",
      api: {
        "GET /api/v1/household/invitations": list,
        "POST /api/v1/household/invitations": problem(
          403,
          "urn:stube:problem:forbidden",
          "You may not grant this role",
        ),
      },
    });
    await user.click(
      await screen.findByRole("button", { name: "Create link" }),
    );
    expect((await screen.findByRole("alert")).textContent).toContain(
      "You may not grant this role",
    );
  });

  it("axe_clean", async () => {
    const user = userEvent.setup();
    const { el } = openAdmin({
      route: "/invitations",
      api: {
        "GET /api/v1/household/invitations": list,
        "POST /api/v1/household/invitations": json(created, 201),
      },
    });
    await user.click(
      await screen.findByRole("button", { name: "Create link" }),
    );
    await screen.findByRole("textbox", { name: "Invitation link" });
    expect(await axeViolations(el)).toEqual([]);
  });
});
