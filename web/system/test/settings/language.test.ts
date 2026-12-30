import { screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { AccountAccess } from "../../src/settings/index.ts";
import { axeViolations } from "../axe.ts";
import { json, me, openSettings, problem } from "./fixtures.ts";

function shell(restarts = true) {
  const restart = vi.fn(() => Promise.resolve(restarts));
  const account: AccountAccess = {
    switchTo: () => Promise.resolve(),
    signOut: () => Promise.resolve(),
    unsaved: () => Promise.resolve({ here: 0, elsewhere: 0 }),
    restart,
  };
  return { account, restart };
}

const save = () =>
  screen.getByRole<HTMLButtonElement>("button", { name: "Save" });
const radio = (name: string) =>
  screen.findByRole<HTMLInputElement>("radio", {
    name: new RegExp(`^${name}`),
  });

describe("Settings: language", () => {
  it("offers four languages and saves the choice", async () => {
    const user = userEvent.setup();
    const { account, restart } = shell();
    let sent: Request | undefined;
    openSettings({
      route: "/language",
      account,
      api: {
        "PATCH /api/v1/me": (request: Request) => {
          sent = request;
          return json({ ...me, language: "de-x-formal" }, 200, {
            etag: '"v2"',
          });
        },
      },
    });
    expect((await radio("Same as this device")).checked).toBe(true);
    expect(screen.getAllByRole("radio")).toHaveLength(4);
    expect(save().disabled).toBe(true);

    await user.click(await radio("Deutsch \\(Sie\\)"));
    // Moving between the choices neither saves nor loads the page.
    expect(sent).toBeUndefined();
    await user.click(save());

    expect(sent?.headers.get("If-Match")).toBe('"v1"');
    expect(await sent?.json()).toEqual({ language: "de-x-formal" });
    await waitFor(() => {
      expect(restart).toHaveBeenCalledOnce();
    });
  });

  it("goes back to the device's language", async () => {
    const user = userEvent.setup();
    let body: unknown;
    openSettings({
      route: "/language",
      account: shell().account,
      api: {
        "GET /api/v1/me": json({ ...me, language: "de" }, 200, {
          etag: '"v1"',
        }),
        "PATCH /api/v1/me": async (request: Request) => {
          body = await request.json();
          return json(me, 200, { etag: '"v2"' });
        },
      },
    });
    expect((await radio("Deutsch \\(du\\)")).checked).toBe(true);
    await user.click(await radio("Same as this device"));
    await user.click(save());
    await waitFor(() => {
      expect(body).toEqual({ language: null });
    });
  });

  it("says when the choice applies if a window stays open", async () => {
    const user = userEvent.setup();
    openSettings({
      route: "/language",
      account: shell(false).account,
      api: {
        "PATCH /api/v1/me": json({ ...me, language: "en" }, 200, {
          etag: '"v2"',
        }),
      },
    });
    await user.click(await radio("English"));
    await user.click(save());
    expect(await screen.findByText(/next time you load the page/)).toBeTruthy();
  });

  it("keeps the choice when the account changed meanwhile", async () => {
    const user = userEvent.setup();
    const { account, restart } = shell();
    const matches: (string | null)[] = [];
    let gets = 0;
    openSettings({
      route: "/language",
      account,
      api: {
        "GET /api/v1/me": () => json(me, 200, { etag: `"v${String(++gets)}"` }),
        "PATCH /api/v1/me": (request: Request) => {
          matches.push(request.headers.get("If-Match"));
          return matches.length === 1
            ? problem(
                412,
                "urn:stube:problem:precondition-failed",
                "Your account changed meanwhile",
              )
            : json({ ...me, language: "de" }, 200, { etag: '"v3"' });
        },
      },
    });
    const german = await radio("Deutsch \\(du\\)");
    await user.click(german);
    await user.click(save());
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Your account changed meanwhile",
    );
    expect(german.checked).toBe(true);
    expect(restart).not.toHaveBeenCalled();

    await user.click(save());
    await waitFor(() => {
      expect(restart).toHaveBeenCalledOnce();
    });
    expect(matches).toEqual(['"v1"', '"v2"']);
  });

  it("axe_clean", async () => {
    const { el } = openSettings({
      route: "/language",
      account: shell().account,
    });
    await radio("English");
    expect(await axeViolations(el)).toEqual([]);
  });
});
