import { screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, members, openAdmin, problem } from "./fixtures.ts";

const household = { id: "stube:core:household:h", name: "Home" };

describe("Admin: the household's name, on Members", () => {
  it("rename_sends_if_match", async () => {
    const user = userEvent.setup();
    const sent: { body: unknown; ifMatch: string | null }[] = [];
    const { ctx } = openAdmin({
      route: "/members",
      api: {
        "GET /api/v1/household/members": members,
        "GET /api/v1/household": json(household, 200, { etag: '"3"' }),
        "PATCH /api/v1/household": async (r: Request) => {
          sent.push({
            body: await r.json(),
            ifMatch: r.headers.get("If-Match"),
          });
          return json({ ...household, name: "Villa" }, 200, { etag: '"4"' });
        },
      },
    });
    const name = await screen.findByRole("textbox", { name: "Household name" });
    await user.clear(name);
    await user.type(name, "Villa");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(sent).toEqual([{ body: { name: "Villa" }, ifMatch: '"3"' }]);
    expect(ctx.calls.toast.map((t) => t.message)).toEqual([
      "Household renamed.",
    ]);
  });

  it("edit_during_save_is_kept", async () => {
    const user = userEvent.setup();
    let answer: (r: Response) => void = () => undefined;
    openAdmin({
      route: "/members",
      api: {
        "GET /api/v1/household/members": members,
        "GET /api/v1/household": json(household, 200, { etag: '"3"' }),
        "PATCH /api/v1/household": () =>
          new Promise<Response>((resolve) => (answer = resolve)),
      },
    });
    const name = await screen.findByRole("textbox", { name: "Household name" });
    await user.clear(name);
    await user.type(name, "Villa");
    await user.click(screen.getByRole("button", { name: "Save" }));
    await user.type(name, "s");
    answer(json({ ...household, name: "Villa" }, 200, { etag: '"4"' }));
    await vi.waitFor(() => {
      expect(screen.getByRole("button", { name: "Save" })).toBeTruthy();
    });
    await new Promise((r) => setTimeout(r, 0));
    expect((name as HTMLInputElement).value).toBe("Villas");
  });

  it("validation_error_shows_at_the_field", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/members",
      api: {
        "GET /api/v1/household/members": members,
        "GET /api/v1/household": json(household, 200, { etag: '"3"' }),
        "PATCH /api/v1/household": problem(
          422,
          "urn:stube:problem:validation",
          "Invalid request",
          { errors: [{ pointer: "/name", detail: "Too long" }] },
        ),
      },
    });
    const name = await screen.findByRole("textbox", { name: "Household name" });
    await user.type(name, "!");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByText("Too long")).toBeTruthy();
  });

  it("sits_below_the_people_in_its_own_card", async () => {
    openAdmin({
      route: "/members",
      api: {
        "GET /api/v1/household": household,
        "GET /api/v1/household/members": members,
      },
    });
    const name = await screen.findByRole("textbox", { name: "Household name" });
    const person = await screen.findByText("Grace Hopper");

    expect(name.compareDocumentPosition(person)).toBe(
      Node.DOCUMENT_POSITION_PRECEDING,
    );
    expect(name.closest(".card")).not.toBe(person.closest(".card"));
    expect(person.closest(".card")).not.toBeNull();
    // The list already says the person's own role.
    expect(screen.queryByText(/^Your role:/)).toBeNull();
  });

  it("save_shows_only_while_the_name_differs", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/members",
      api: {
        "GET /api/v1/household/members": members,
        "GET /api/v1/household": json(household, 200, { etag: '"3"' }),
        "PATCH /api/v1/household": json({ ...household, name: "Homes" }, 200, {
          etag: '"4"',
        }),
      },
    });
    const name = await screen.findByRole("textbox", { name: "Household name" });
    const save = () => screen.queryByRole("button", { name: "Save" });
    expect(save()).toBeNull();

    await user.type(name, "s");
    expect(save()).not.toBeNull();
    await user.type(name, "{Backspace}");
    expect(save()).toBeNull();

    await user.type(name, "s");
    await user.click(screen.getByRole("button", { name: "Save" }));
    await vi.waitFor(() => {
      expect(save()).toBeNull();
    });
    // The button is gone; focus stays with the name.
    expect(document.activeElement).toBe(name);
  });

  it("axe_clean", async () => {
    const { el } = openAdmin({
      route: "/members",
      api: {
        "GET /api/v1/household": household,
        "GET /api/v1/household/members": members,
      },
    });
    await screen.findByRole("textbox", { name: "Household name" });
    await screen.findByText("Grace Hopper");
    expect(await axeViolations(el)).toEqual([]);
  });
});
