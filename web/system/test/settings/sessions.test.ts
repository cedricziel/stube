import { screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { axeViolations } from "../axe.ts";
import type { AccountAccess } from "../../src/settings/appearance.ts";
import { json, openSettings, problem } from "./fixtures.ts";

const sessions = {
  items: [
    {
      id: "s1",
      client: "Stube web",
      household: "Home",
      created_at: "2026-12-01T08:00:00Z",
      last_used_at: "2026-12-06T09:00:00Z",
      ip: "192.0.2.1",
      current: true,
    },
    {
      id: "s2",
      client: "Stube for Android",
      household: "Home",
      created_at: "2026-11-20T08:00:00Z",
      last_used_at: null,
      ip: null,
      current: false,
    },
  ],
  next_cursor: null,
};

/** The shell's account when every window closes. */
const agrees: AccountAccess["signOut"] = async (how) => {
  await how?.first?.();
};

describe("Settings: sessions", () => {
  it("marks_current_and_ends_other", async () => {
    const user = userEvent.setup();
    const { ctx, el } = openSettings({
      route: "/sessions",
      api: {
        "GET /api/v1/me/sessions": sessions,
        "DELETE /api/v1/me/sessions/s2": json(undefined, 204),
      },
    });
    const current = (await screen.findByText("Stube web")).closest("li");
    const other = screen.getByText("Stube for Android").closest("li");
    if (!current || !other) throw new Error("rows missing");
    expect(within(current).getByText("This device")).toBeTruthy();
    expect(within(current).queryByRole("button")).toBeNull();

    await user.click(
      within(other).getByRole("button", { name: "Sign out Stube for Android" }),
    );
    const confirm = () =>
      within(
        screen.getByRole("dialog", { name: "Sign out Stube for Android?" }),
      );
    expect(confirm().getByText(/Home · signed in/).textContent).toEqual(
      within(other).getByText(/signed in/).textContent,
    );
    expect(await axeViolations(el)).toEqual([]);
    await user.click(confirm().getByRole("button", { name: "Cancel" }));
    expect(ctx.calls.api).not.toContain("DELETE /api/v1/me/sessions/s2");
    await user.click(within(other).getByRole("button"));
    await user.click(confirm().getByRole("button", { name: "Sign out" }));
    expect(ctx.calls.api).toContain("DELETE /api/v1/me/sessions/s2");
    expect(screen.queryByText("Stube for Android")).toBeNull();
    expect(ctx.calls.toast.map((t) => t.message)).toEqual([
      "Stube for Android was signed out.",
    ]);
  });

  it("denied_sign_out_requires_fresh_confirmation", async () => {
    const user = userEvent.setup();
    const { ctx } = openSettings({
      route: "/sessions",
      api: {
        "GET /api/v1/me/sessions": sessions,
        "DELETE /api/v1/me/sessions/s2": problem(
          403,
          "urn:stube:problem:forbidden",
          "Sign-out denied",
        ),
      },
    });
    await user.click(
      await screen.findByRole("button", { name: "Sign out Stube for Android" }),
    );
    await user.click(
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "Sign out",
      }),
    );
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Sign-out denied",
    );
    await user.click(
      screen.getByRole("button", { name: "Sign out Stube for Android" }),
    );
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(
      ctx.calls.api.filter((call) => call.startsWith("DELETE")),
    ).toHaveLength(1);
    expect(ctx.calls.toast).toEqual([]);
  });

  it("load_failure_shows_problem_view", async () => {
    openSettings({
      route: "/sessions",
      api: {
        "GET /api/v1/me/sessions": problem(
          503,
          "urn:stube:problem:unavailable",
          "Try again later",
        ),
      },
    });
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Try again later",
    );
  });

  const everywhere = async (user: ReturnType<typeof userEvent.setup>) => {
    await user.click(
      await screen.findByRole("button", { name: "Sign out everywhere" }),
    );
    return within(screen.getByRole("dialog", { name: "Sign out everywhere?" }));
  };

  it("signs_out_everywhere_but_here_by_default", async () => {
    const user = userEvent.setup();
    const bodies: unknown[] = [];
    let listed = sessions;
    const { ctx } = openSettings({
      route: "/sessions",
      api: {
        "GET /api/v1/me/sessions": () => json(listed),
        "POST /api/v1/me/sign-out": async (request: Request) => {
          bodies.push(await request.json());
          listed = { ...sessions, items: sessions.items.slice(0, 1) };
          return json(undefined, 204);
        },
      },
    });
    const dialog = await everywhere(user);
    expect(
      dialog.getByRole<HTMLInputElement>("checkbox", {
        name: "Keep this device signed in",
      }).checked,
    ).toBe(true);
    expect(
      dialog.getByRole<HTMLInputElement>("checkbox", {
        name: "Also revoke app passwords and access tokens",
      }).checked,
    ).toBe(false);
    expect(ctx.calls.api).not.toContain("POST /api/v1/me/sign-out");

    await user.click(dialog.getByRole("button", { name: "Sign out" }));
    await waitFor(() => {
      expect(screen.queryByText("Stube for Android")).toBeNull();
    });
    expect(bodies).toEqual([
      { keep_current: true, revoke_app_credentials: false },
    ]);
    expect(screen.getByText("Stube web")).toBeTruthy();
    expect(ctx.calls.toast.map((t) => t.message)).toEqual([
      "Your other devices were signed out.",
    ]);
  });

  it("signs_this_device_out_too_when_chosen", async () => {
    const user = userEvent.setup();
    const bodies: unknown[] = [];
    const signOut = vi.fn(agrees);
    openSettings({
      route: "/sessions",
      account: {
        switchTo: () => Promise.resolve(),
        signOut,
        unsaved: () => Promise.resolve({ here: 0, elsewhere: 0 }),
        restart: () => Promise.resolve(true),
      },
      api: {
        "GET /api/v1/me/sessions": sessions,
        "POST /api/v1/me/sign-out": async (request: Request) => {
          bodies.push(await request.json());
          return json(undefined, 204);
        },
      },
    });
    const dialog = await everywhere(user);
    await user.click(
      dialog.getByRole("checkbox", { name: "Keep this device signed in" }),
    );
    await user.click(
      dialog.getByRole("checkbox", {
        name: "Also revoke app passwords and access tokens",
      }),
    );
    await user.click(dialog.getByRole("button", { name: "Sign out" }));
    await waitFor(() => {
      expect(signOut).toHaveBeenCalledOnce();
    });
    expect(bodies).toEqual([
      { keep_current: false, revoke_app_credentials: true },
    ]);
  });

  it.each([
    [true, false],
    [false, true],
  ])(
    "says_what_a_sign_out_here_deletes (this device stays: %s)",
    async (stays, warned) => {
      const user = userEvent.setup();
      const signOut = vi.fn(agrees);
      openSettings({
        route: "/sessions",
        account: {
          switchTo: () => Promise.resolve(),
          signOut,
          unsaved: () => Promise.resolve({ here: 1, elsewhere: 1 }),
          restart: () => Promise.resolve(true),
        },
        api: {
          "GET /api/v1/me/sessions": sessions,
          "POST /api/v1/me/sign-out": () => json(undefined, 204),
        },
      });
      const dialog = await everywhere(user);
      if (!stays)
        await user.click(
          dialog.getByRole("checkbox", { name: "Keep this device signed in" }),
        );
      expect(
        !!dialog.queryByText(/Text in 2 notes is only on this device/u),
      ).toBe(warned);
      await user.click(
        dialog.getByRole("button", {
          name: warned ? "Sign out and delete" : "Sign out",
        }),
      );
      await waitFor(() => {
        expect(signOut.mock.calls.map(([how]) => how?.forget)).toEqual(
          warned ? [true] : [],
        );
      });
    },
  );

  it("a_window_that_stays_open_sends_nothing", async () => {
    const user = userEvent.setup();
    const ended = vi.fn(() => json(undefined, 204));
    // The shell's account does nothing when a window refuses to close.
    const signOut = vi.fn(() => Promise.resolve());
    openSettings({
      route: "/sessions",
      account: {
        switchTo: () => Promise.resolve(),
        signOut,
        unsaved: () => Promise.resolve({ here: 1, elsewhere: 0 }),
        restart: () => Promise.resolve(false),
      },
      api: {
        "GET /api/v1/me/sessions": sessions,
        "POST /api/v1/me/sign-out": ended,
      },
    });
    const dialog = await everywhere(user);
    await user.click(
      dialog.getByRole("checkbox", { name: "Keep this device signed in" }),
    );
    await user.click(
      dialog.getByRole("button", { name: "Sign out and delete" }),
    );
    await waitFor(() => {
      expect(signOut).toHaveBeenCalledOnce();
    });
    expect(ended).not.toHaveBeenCalled();
  });

  it("refused_sign_out_everywhere_shows_problem_title", async () => {
    const user = userEvent.setup();
    openSettings({
      route: "/sessions",
      api: {
        "GET /api/v1/me/sessions": sessions,
        "POST /api/v1/me/sign-out": problem(
          503,
          "urn:stube:problem:unavailable",
          "Try again later",
        ),
      },
    });
    const dialog = await everywhere(user);
    await user.click(dialog.getByRole("button", { name: "Sign out" }));
    expect((await dialog.findByRole("alert")).textContent).toContain(
      "Try again later",
    );
    expect(screen.getByText("Stube for Android")).toBeTruthy();
  });

  it("sign_out_everywhere_axe_clean", async () => {
    const { el } = openSettings({
      route: "/sessions",
      api: { "GET /api/v1/me/sessions": sessions },
    });
    await everywhere(userEvent.setup());
    expect(await axeViolations(el)).toEqual([]);
  });

  it("axe_clean", async () => {
    const { el } = openSettings({
      route: "/sessions",
      api: { "GET /api/v1/me/sessions": sessions },
    });
    await screen.findByText("Stube web");
    expect(await axeViolations(el)).toEqual([]);
  });
});
