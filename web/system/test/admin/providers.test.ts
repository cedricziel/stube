import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, openAdmin, problem } from "./fixtures.ts";

const kanidm = {
  id: "0190a000-0000-7000-8000-000000000001",
  slug: "kanidm",
  display_name: "Kanidm",
  issuer: "https://idm.example/oauth2/openid/stube",
  client_id: "stube",
  has_client_secret: true,
  scopes: ["openid", "profile", "email"],
  enabled: true,
  allow_account_creation: false,
  trusted_for_auto_join: false,
};
const PATH = "/api/v1/admin/identity-providers";
const { id, slug, issuer, has_client_secret, ...settings } = kanidm;

const api = (items: unknown[] = [kanidm]) => ({
  "GET /api/v1/me": { instance_admin: true },
  "GET /api/v1/household/join-rules": { items: [], providers: [] },
  "GET /api/v1/household/audit/recoveries": { items: [] },
  "GET /.well-known/stube": { public_url: "https://home.example" },
  [`GET ${PATH}`]: { items },
});

const manage = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.click(
    await screen.findByRole("button", { name: "Manage sign-in providers" }),
  );
};
const field = (name: string) => screen.getByLabelText(name);

describe("Admin: sign-in providers", () => {
  it("only_instance_admins_see_them", async () => {
    openAdmin({
      route: "/sign-in",
      api: { ...api(), "GET /api/v1/me": { instance_admin: false } },
    });
    await screen.findByText("No rules yet: the household is invite-only.");
    expect(screen.queryByText("Sign-in providers")).toBeNull();
  });

  it("list_waits_until_asked_for", async () => {
    const user = userEvent.setup();
    let reads = 0;
    openAdmin({
      route: "/sign-in",
      api: {
        ...api(),
        [`GET ${PATH}`]: () => {
          reads += 1;
          return json({ items: [kanidm] });
        },
      },
    });
    await screen.findByRole("button", { name: "Manage sign-in providers" });
    expect(reads).toBe(0);
    await manage(user);
    const list = within(
      await screen.findByRole("list", { name: "Sign-in providers" }),
    );
    expect(list.getByText(issuer)).toBeTruthy();
    expect(reads).toBe(1);
  });

  it("adds_a_provider_and_shows_its_redirect_url", async () => {
    const user = userEvent.setup();
    const bodies: unknown[] = [];
    openAdmin({
      route: "/sign-in",
      api: {
        ...api([]),
        [`POST ${PATH}`]: async (request: Request) => {
          bodies.push(await request.json());
          return bodies.length === 1
            ? problem(400, "urn:stube:problem:validation", "Not valid", {
                errors: [{ pointer: "/issuer", detail: "It cannot be read." }],
              })
            : json(kanidm, 201);
        },
      },
    });
    await manage(user);
    await user.click(
      await screen.findByRole("button", { name: "Add provider" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    await user.type(field("Name"), "Kanidm");
    await user.type(field("Short name"), "kanidm");
    expect(
      dialog.getByText("https://home.example/login/federated/kanidm/callback"),
    ).toBeTruthy();
    await user.type(field("Issuer URL"), issuer);
    await user.type(field("Client ID"), "stube");
    await user.type(field("Client secret"), "s3cret");
    const submit = dialog.getByRole("button", { name: "Add provider" });
    await user.click(submit);
    expect(await dialog.findByText("It cannot be read.")).toBeTruthy();
    await user.click(submit);
    expect(
      await screen.findByRole("list", { name: "Sign-in providers" }),
    ).toBeTruthy();
    expect(bodies[1]).toEqual({
      slug: "kanidm",
      display_name: "Kanidm",
      issuer,
      client_id: "stube",
      client_secret: "s3cret",
    });
  });

  it("edit_keeps_the_secret_unless_typed", async () => {
    const user = userEvent.setup();
    const bodies: unknown[] = [];
    openAdmin({
      route: "/sign-in",
      api: {
        ...api(),
        [`PUT ${PATH}/${id}`]: async (request: Request) => {
          const body = (await request.json()) as object;
          bodies.push(body);
          return json({ ...kanidm, ...body });
        },
      },
    });
    await manage(user);
    await user.click(
      await screen.findByRole("switch", { name: "Sign in with Kanidm" }),
    );
    expect(bodies).toEqual([{ ...settings, enabled: false }]);
    await user.click(screen.getByRole("button", { name: "Edit Kanidm" }));
    await user.clear(field("Name"));
    await user.type(field("Name"), "Home ID");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(
      await screen.findByRole("switch", { name: "Sign in with Home ID" }),
    ).toBeTruthy();
    expect(bodies[1]).toEqual({
      ...settings,
      enabled: false,
      display_name: "Home ID",
    });
  });

  it("removal_is_confirmed_and_a_provider_in_use_stays", async () => {
    const user = userEvent.setup();
    let deletes = 0;
    openAdmin({
      route: "/sign-in",
      api: {
        ...api(),
        [`DELETE ${PATH}/${id}`]: () => {
          deletes += 1;
          return deletes === 1
            ? problem(409, "urn:stube:problem:conflict", "Conflict", {
                detail: "accounts are linked to this provider",
              })
            : new Response(null, { status: 204 });
        },
      },
    });
    await manage(user);
    const remove = async () => {
      await user.click(
        await screen.findByRole("button", { name: "Edit Kanidm" }),
      );
      await user.click(screen.getByRole("button", { name: "Remove provider" }));
      return within(
        await screen.findByRole("dialog", { name: "Remove Kanidm?" }),
      );
    };
    const ask = await remove();
    expect(ask.getByText(/join rules that use it/)).toBeTruthy();
    await user.click(ask.getByRole("button", { name: "Cancel" }));
    expect(deletes).toBe(0);
    const again = await remove();
    await user.click(again.getByRole("button", { name: "Remove provider" }));
    expect(
      await screen.findByText("accounts are linked to this provider"),
    ).toBeTruthy();
    const last = await remove();
    await user.click(last.getByRole("button", { name: "Remove provider" }));
    expect(await screen.findByText("No providers yet.")).toBeTruthy();
  });

  it("axe_clean", async () => {
    const user = userEvent.setup();
    const { el } = openAdmin({ route: "/sign-in", api: api() });
    await manage(user);
    await user.click(
      await screen.findByRole("button", { name: "Edit Kanidm" }),
    );
    expect(await axeViolations(el)).toEqual([]);
  });
});
