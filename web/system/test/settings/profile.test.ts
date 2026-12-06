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

  it("stale_etag_reloads_and_keeps_edits", async () => {
    const user = userEvent.setup();
    let gets = 0;
    const matches: (string | null)[] = [];
    let patches = 0;
    openSettings({
      api: {
        "GET /api/v1/me": () =>
          ++gets === 1
            ? json(me, 200, { etag: '"v1"' })
            : json({ ...me, username: "ada2" }, 200, { etag: '"v2"' }),
        "PATCH /api/v1/me": (request: Request) => {
          matches.push(request.headers.get("If-Match"));
          return ++patches === 1
            ? problem(
                412,
                "urn:stube:problem:precondition-failed",
                "The profile changed meanwhile",
              )
            : json({ ...me, username: "ada2", display_name: "Ada King" }, 200, {
                etag: '"v3"',
              });
        },
      },
    });
    const name = await screen.findByRole("textbox", { name: "Display name" });
    await user.clear(name);
    await user.type(name, "Ada King");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect((await screen.findByRole("alert")).textContent).toContain(
      "The profile changed meanwhile",
    );
    expect(
      screen.getByRole<HTMLInputElement>("textbox", { name: "Username" }).value,
    ).toBe("ada2");
    expect(name).toHaveProperty("value", "Ada King");

    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(matches).toEqual(['"v1"', '"v2"']);
  });

  it("problem_without_matching_field_shows_title", async () => {
    const user = userEvent.setup();
    openSettings({
      api: {
        "PATCH /api/v1/me": problem(
          400,
          "urn:stube:problem:validation",
          "Check your profile",
          {
            errors: [{ pointer: "", detail: "Nothing to change." }],
          },
        ),
      },
    });
    const name = await screen.findByRole("textbox", { name: "Display name" });
    await user.type(name, "!");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Check your profile",
    );
  });
});
