import { ProblemError } from "@stube/sdk";
import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { TextField } from "../src/index.ts";
import { axeViolations } from "./axe.ts";

const problem = new ProblemError(
  {
    type: "urn:stube:problem:validation",
    title: "Validation failed",
    status: 400,
    errors: [{ pointer: "/name", detail: "Name must not be empty" }],
  },
  new Response(null, { status: 400 }),
);

describe("TextField", () => {
  it("keyboard_and_roles", async () => {
    const user = userEvent.setup();
    render(TextField, {
      label: "Folder name",
      description: "Shown in the sidebar",
      required: true,
    });
    const input = screen.getByRole<HTMLInputElement>("textbox", {
      name: "Folder name",
    });
    expect(input.required).toBe(true);
    expect(screen.getByText("Shown in the sidebar").id).toBe(
      input.getAttribute("aria-describedby"),
    );
    await user.tab();
    await user.keyboard("Holidays");
    expect(input.value).toBe("Holidays");
  });

  it("problem_pointer_becomes_field_error", () => {
    render(TextField, {
      label: "Folder name",
      description: "Shown in the sidebar",
      pointer: "/name",
      problem,
    });
    const input = screen.getByRole("textbox", { name: "Folder name" });
    expect(input.getAttribute("aria-invalid")).toBe("true");
    const described = (input.getAttribute("aria-describedby") ?? "").split(" ");
    const error = screen.getByText("Name must not be empty");
    expect(described).toContain(error.id);
    expect(described).toHaveLength(2);
  });

  it("other_pointers_leave_field_valid", () => {
    render(TextField, {
      label: "Email",
      type: "email",
      pointer: "/email",
      problem,
    });
    const input = screen.getByRole("textbox", { name: "Email" });
    expect(input.getAttribute("aria-invalid")).toBeNull();
  });

  it("keeps_caller_class_and_description", () => {
    render(TextField, {
      label: "Name",
      class: "wide",
      "aria-describedby": "hint",
      description: "Shown in the sidebar",
    });
    const input = screen.getByRole("textbox");
    expect(input.classList).toContain("wide");
    expect(input.getAttribute("aria-describedby")?.split(" ")).toContain(
      "hint",
    );
  });

  it("axe_clean", async () => {
    const { container } = render(TextField, {
      label: "Folder name",
      error: "Name must not be empty",
    });
    expect(await axeViolations(container)).toEqual([]);
  });
});
