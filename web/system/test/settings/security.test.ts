import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import jsQR from "jsqr";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, openSettings, problem, me } from "./fixtures.ts";

const passkey = {
  id: "p1",
  name: "Laptop",
  possibly_cloned: false,
  created_at: "2026-11-01T08:00:00Z",
  last_used_at: "2026-12-05T08:00:00Z",
};
const start = {
  ceremony: "c1",
  options: {
    publicKey: {
      challenge: "AQID",
      rp: { id: "stube.example.test", name: "Stube" },
      user: { id: "BAU", name: "ada", displayName: "Ada Lovelace" },
      pubKeyCredParams: [{ type: "public-key", alg: -7 }],
      excludeCredentials: [{ type: "public-key", id: "Bg" }],
    },
  },
};
const stepUp = () =>
  problem(401, "urn:stube:problem:step-up-required", "Confirm it's you");
const bytes = (...values: number[]) => new Uint8Array(values).buffer;

let create: ReturnType<typeof vi.fn>;
beforeEach(() => {
  create = vi.fn(() =>
    Promise.resolve({
      id: "AQI",
      rawId: bytes(1, 2),
      type: "public-key",
      response: { attestationObject: bytes(3), clientDataJSON: bytes(4) },
      getClientExtensionResults: () => ({}),
    }),
  );
  vi.stubGlobal("PublicKeyCredential", vi.fn());
  Object.defineProperty(navigator, "credentials", {
    value: { create },
    configurable: true,
  });
});
afterEach(() => {
  vi.unstubAllGlobals();
});

const setUp = async (user: ReturnType<typeof userEvent.setup>) =>
  user.click(await screen.findByRole("button", { name: "Set up a password" }));

/** Everything a page could give the key away with: fields, links and text. */
const keyInPage = (el: HTMLElement) =>
  el.innerHTML.includes("otpauth:") ||
  [...el.querySelectorAll("input")].some((i) =>
    /^[A-Z2-7]{32}$/.test(i.value.replace(/\s/g, "")),
  );

const openSecurity = (api: Record<string, unknown> = {}) =>
  openSettings({
    route: "/security",
    api: {
      "GET /api/v1/me/passkeys": { items: [passkey] },
      "GET /api/v1/me/recovery-codes": { unused: true },
      ...api,
    },
  });

/** What a camera reads from the drawn code, whose dark squares are one path. */
const scan = (svg: Element): string | undefined => {
  const size = Number(svg.getAttribute("viewBox")?.split(" ")[2]);
  const dots = 4;
  const side = size * dots;
  const pixels = new Uint8ClampedArray(side * side * 4).fill(255);
  const path = svg.querySelector("path")?.getAttribute("d") ?? "";
  for (const [, x, y] of path.matchAll(/M(\d+) (\d+)h1v1h-1z/g))
    for (let dy = 0; dy < dots; dy++)
      for (let dx = 0; dx < dots; dx++) {
        const at = ((Number(y) * dots + dy) * side + Number(x) * dots + dx) * 4;
        pixels.set([0, 0, 0], at);
      }
  return jsQR(pixels, side, side)?.data;
};

/** The key as the page shows it, in groups. */
const shownKey = () =>
  screen.getByRole("group", { name: "Setup key" }).querySelector("code")
    ?.textContent ?? "";
const noKeyShown = () => {
  expect(screen.queryByRole("group", { name: "Setup key" })).toBeNull();
};

describe("Settings: security", () => {
  it("passkey_registration_needs_step_up_then_succeeds", async () => {
    const user = userEvent.setup();
    let starts = 0;
    const finished: unknown[] = [];
    const { ctx } = openSecurity({
      "POST /api/v1/me/passkeys/registration": () =>
        ++starts === 1 ? stepUp() : json(start),
      "POST /api/v1/me/passkeys/registration/finish": async (r: Request) => {
        finished.push(await r.json());
        return json({ id: "p2", name: "Phone" }, 201);
      },
    });
    await user.type(
      await screen.findByRole("textbox", { name: "Passkey name" }),
      "Phone",
    );
    const add = screen.getByRole("button", { name: "Add passkey" });
    await user.click(add);
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Confirm it's you",
    );
    expect(create).not.toHaveBeenCalled();

    await user.click(add);
    await vi.waitFor(() => {
      expect(finished).toHaveLength(1);
    });
    const options = (
      create.mock.calls[0]?.[0] as {
        publicKey: PublicKeyCredentialCreationOptions;
      }
    ).publicKey;
    expect(new Uint8Array(options.challenge as ArrayBuffer)).toEqual(
      new Uint8Array([1, 2, 3]),
    );
    expect(new Uint8Array(options.user.id as ArrayBuffer)).toEqual(
      new Uint8Array([4, 5]),
    );
    expect(finished[0]).toEqual({
      ceremony: "c1",
      name: "Phone",
      credential: {
        id: "AQI",
        rawId: "AQI",
        type: "public-key",
        response: { attestationObject: "Aw", clientDataJSON: "BA" },
        extensions: {},
      },
    });
    expect(await screen.findByText("Phone")).toBeTruthy();
    expect(ctx.calls.toast.map((t) => t.message)).toContain("Passkey added.");
  });

  it("cancelled_ceremony_adds_nothing", async () => {
    const user = userEvent.setup();
    create.mockRejectedValueOnce(new DOMException("no", "NotAllowedError"));
    const { ctx } = openSecurity({
      "POST /api/v1/me/passkeys/registration": start,
    });
    await user.click(
      await screen.findByRole("button", { name: "Add passkey" }),
    );
    expect((await screen.findByRole("alert")).textContent).toContain(
      "No passkey was added",
    );
    expect(ctx.calls.api).not.toContain(
      "POST /api/v1/me/passkeys/registration/finish",
    );
  });

  it("removing_last_passkey_shows_why", async () => {
    const user = userEvent.setup();
    openSecurity({
      "DELETE /api/v1/me/passkeys/p1": problem(
        409,
        "urn:stube:problem:conflict",
        "Conflict",
        { detail: "the last sign-in method cannot be removed" },
      ),
    });
    await user.click(
      await screen.findByRole("button", { name: "Remove passkey Laptop" }),
    );
    await user.click(
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "Remove",
      }),
    );
    expect((await screen.findByRole("alert")).textContent).toContain(
      "the last sign-in method cannot be removed",
    );
    expect(screen.getByText("Laptop")).toBeTruthy();
  });

  it("invalid_name_shows_at_the_field", async () => {
    const user = userEvent.setup();
    openSecurity({
      "POST /api/v1/me/passkeys/registration": start,
      "POST /api/v1/me/passkeys/registration/finish": problem(
        422,
        "urn:stube:problem:validation",
        "Invalid request",
        { errors: [{ pointer: "/name", detail: "Name is too long" }] },
      ),
    });
    await user.click(
      await screen.findByRole("button", { name: "Add passkey" }),
    );
    expect(await screen.findByText("Name is too long")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("device_with_a_passkey_says_so", async () => {
    const user = userEvent.setup();
    create.mockRejectedValueOnce(new DOMException("dup", "InvalidStateError"));
    openSecurity({ "POST /api/v1/me/passkeys/registration": start });
    await user.click(
      await screen.findByRole("button", { name: "Add passkey" }),
    );
    expect((await screen.findByRole("alert")).textContent).toContain(
      "This device already has a passkey for your account.",
    );
  });

  it("different_repeated_password_is_not_sent", async () => {
    const user = userEvent.setup();
    const { ctx } = openSecurity();
    await setUp(user);
    await user.type(screen.getByLabelText("New password"), "one password");
    await user.type(screen.getByLabelText("Repeat password"), "another one");
    await user.type(
      screen.getByRole("textbox", { name: "Code from the app" }),
      "123456",
    );
    await user.click(screen.getByRole("button", { name: "Set password" }));
    expect(await screen.findByText("The passwords differ.")).toBeTruthy();
    expect(ctx.calls.api).not.toContain("PUT /api/v1/me/password");
  });

  it("without_webauthn_offers_no_passkey", async () => {
    vi.stubGlobal("PublicKeyCredential", undefined);
    openSecurity();
    expect(
      await screen.findByText("This browser cannot create passkeys."),
    ).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Add passkey" })).toBeNull();
  });

  it("authenticator_key_shows_only_after_the_button_and_not_after_leaving", async () => {
    const user = userEvent.setup();
    const first = openSecurity();
    await screen.findByRole("button", { name: "Set up a password" });
    expect(keyInPage(first.el)).toBe(false);
    noKeyShown();

    await setUp(user);
    expect(keyInPage(first.el)).toBe(true);
    expect(document.activeElement).toBe(screen.getByLabelText("New password"));

    await (await first.handle).unmount();
    const again = openSecurity();
    await screen.findByRole("button", { name: "Set up a password" });
    expect(keyInPage(again.el)).toBe(false);
  });

  it("account_with_a_password_offers_to_change_it", async () => {
    openSecurity({
      "GET /api/v1/me": json({ ...me, password_sign_in: true }, 200),
    });
    expect(
      await screen.findByRole("button", { name: "Change password" }),
    ).toBeTruthy();
    expect(
      screen.queryByRole("button", { name: "Set up a password" }),
    ).toBeNull();
  });

  it("shown_key_is_a_code_to_scan_and_can_be_copied", async () => {
    const user = userEvent.setup();
    const { el, ctx } = openSecurity();
    await screen.findByRole("button", { name: "Set up a password" });
    expect(
      screen.queryByRole("img", { name: "QR code for your authenticator app" }),
    ).toBeNull();
    await setUp(user);

    const code = await screen.findByRole("img", {
      name: "QR code for your authenticator app",
    });
    const link = screen
      .getByRole("link", { name: "Open in an authenticator app" })
      .getAttribute("href");
    expect(scan(code)).toBe(link);
    const key = shownKey();
    expect(code.getAttribute("aria-label")).not.toContain(key.slice(0, 4));

    await user.click(screen.getByRole("button", { name: "Copy key" }));
    expect(await navigator.clipboard.readText()).toBe(key.replace(/\s/g, ""));
    expect(ctx.calls.toast.map((t) => t.message)).toContain("Key copied.");
    expect(await axeViolations(el)).toEqual([]);
  });

  it("password_sends_shown_totp_secret_and_code", async () => {
    const user = userEvent.setup();
    const sent: Record<string, string>[] = [];
    const { ctx } = openSecurity({
      "PUT /api/v1/me/password": async (r: Request) => {
        const body = (await r.json()) as Record<string, string>;
        sent.push(body);
        return sent.length === 1
          ? problem(422, "urn:stube:problem:validation", "Invalid request", {
              errors: [
                { pointer: "/totp_code", detail: "That code is wrong" },
                { pointer: "/totp_secret", detail: "That key is not usable" },
              ],
            })
          : json(undefined, 204);
      },
    });
    await setUp(user);
    await screen.findByRole("group", { name: "Setup key" });
    const secret = shownKey().replace(/\s/g, "");
    expect(secret).toMatch(/^[A-Z2-7]{32}$/);
    await vi.waitFor(() => {
      expect(
        screen
          .getByRole("link", { name: "Open in an authenticator app" })
          .getAttribute("href"),
      ).toBe(
        `otpauth://totp/Stube:ada?secret=${secret}&issuer=Stube&algorithm=SHA1&digits=6&period=30`,
      );
    });
    await user.type(
      screen.getByLabelText("New password"),
      "correct horse battery",
    );
    await user.type(
      screen.getByLabelText("Repeat password"),
      "correct horse battery",
    );
    const code = screen.getByRole("textbox", { name: "Code from the app" });
    await user.type(code, "123456");
    const save = screen.getByRole("button", { name: "Set password" });
    await user.click(save);
    expect(await screen.findByText("That code is wrong")).toBeTruthy();
    expect(
      within(screen.getByRole("group", { name: "Setup key" })).getByRole(
        "alert",
      ).textContent,
    ).toContain("That key is not usable");
    expect(sent[0]).toEqual({
      password: "correct horse battery",
      totp_secret: secret,
      totp_code: "123456",
    });

    await user.clear(code);
    await user.type(code, "654321");
    await user.click(save);
    await vi.waitFor(() => {
      expect(ctx.calls.toast.map((t) => t.message)).toContain(
        "Password and authenticator saved.",
      );
    });
    expect(sent[1]?.["totp_secret"]).toBe(secret);
    // The saved key is not offered again; a new change starts with a new one.
    noKeyShown();
    await user.click(screen.getByRole("button", { name: "Change password" }));
    const next = shownKey();
    expect(next.replace(/\s/g, "")).not.toBe(secret);
    expect(screen.getByLabelText<HTMLInputElement>("New password").value).toBe(
      "",
    );
  });

  it("recovery_codes_missing_is_said_until_a_set_exists", async () => {
    const user = userEvent.setup();
    openSecurity({
      "GET /api/v1/me/recovery-codes": { unused: false },
      "POST /api/v1/me/recovery-codes": json({ codes: ["AAAA-BBBB"] }, 201),
    });
    expect(await screen.findByText(/You have no recovery codes/)).toBeDefined();
    await user.click(
      screen.getByRole("button", { name: "Create recovery codes" }),
    );
    // Nothing stops working, so there is nothing to confirm.
    expect(screen.queryByRole("dialog")).toBeNull();
    await screen.findByRole("list", { name: "Recovery codes" });
    expect(screen.queryByText(/You have no recovery codes/)).toBeNull();
  });

  it("recovery_codes_shown_once", async () => {
    const user = userEvent.setup();
    const { ctx } = openSecurity({
      "POST /api/v1/me/recovery-codes": json(
        { codes: ["AAAA-BBBB", "CCCC-DDDD"] },
        201,
      ),
    });
    await user.click(
      await screen.findByRole("button", { name: "Create new recovery codes" }),
    );
    expect(ctx.calls.api).not.toContain("POST /api/v1/me/recovery-codes");
    await user.click(
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "Create codes",
      }),
    );
    const codes = await screen.findByRole("list", { name: "Recovery codes" });
    expect(
      within(codes)
        .getAllByRole("listitem")
        .map((li) => li.textContent),
    ).toEqual(["AAAA-BBBB", "CCCC-DDDD"]);
    await user.click(screen.getByRole("button", { name: "Done" }));
    expect(screen.queryByText("AAAA-BBBB")).toBeNull();
  });

  it("axe_clean", async () => {
    const { el } = openSecurity();
    await screen.findByText("Laptop");
    expect(await axeViolations(el)).toEqual([]);
  });
});
