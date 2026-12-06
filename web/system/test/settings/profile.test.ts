import { screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, me, openSettings, problem } from "./fixtures.ts";

describe("Settings: profile", () => {
  it("saves_changed_fields_with_if_match", async () => {
    const user = userEvent.setup();
    let sent: Request | undefined;
    const { ctx } = openSettings({
      api: {
        "PATCH /api/v1/me": (request: Request) => {
          sent = request;
          return json({ ...me, display_name: "Ada King" }, 200, {
            etag: '"v2"',
          });
        },
      },
    });
    const name = await screen.findByRole("textbox", { name: "Display name" });
    expect(
      screen.getByRole<HTMLInputElement>("textbox", { name: "Email" }).readOnly,
    ).toBe(true);
    await user.clear(name);
    await user.type(name, "Ada King");
    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(sent?.headers.get("If-Match")).toBe('"v1"');
    expect(await sent?.json()).toEqual({ display_name: "Ada King" });
    expect(ctx.calls.toast.map((t) => t.message)).toEqual(["Profile saved."]);
  });

  it("validation_pointer_shows_at_field", async () => {
    const user = userEvent.setup();
    openSettings({
      api: {
        "PATCH /api/v1/me": problem(
          400,
          "urn:stube:problem:validation",
          "Check the highlighted fields",
          {
            errors: [
              { pointer: "/username", detail: "That username is taken." },
            ],
          },
        ),
      },
    });
    const username = await screen.findByRole("textbox", { name: "Username" });
    await user.clear(username);
    await user.type(username, "grace");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByText("That username is taken.")).toBeTruthy();
    expect(username.getAttribute("aria-invalid")).toBe("true");
  });

  it("axe_clean", async () => {
    const { el } = openSettings();
    await screen.findByRole("textbox", { name: "Display name" });
    expect(await axeViolations(el)).toEqual([]);
  });
});
