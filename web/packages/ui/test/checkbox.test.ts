import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { Checkbox } from "../src/index.ts";
import { axeViolations } from "./axe.ts";

describe("Checkbox", () => {
  it("keyboard_and_roles", async () => {
    const user = userEvent.setup();
    render(Checkbox, {
      label: "Select all",
      description: "Includes hidden files",
      indeterminate: true,
    });
    const box = screen.getByRole<HTMLInputElement>("checkbox", {
      name: "Select all",
    });
    expect(box.indeterminate).toBe(true);
    expect(box.getAttribute("aria-describedby")).toBeTruthy();
    expect(screen.getByText("Includes hidden files").id).toBe(
      box.getAttribute("aria-describedby"),
    );

    await user.tab();
    await user.keyboard(" ");
    expect(box.checked).toBe(true);
    expect(box.indeterminate).toBe(false);
  });

  it("axe_clean", async () => {
    const { container } = render(Checkbox, { label: "Remember me" });
    expect(await axeViolations(container)).toEqual([]);
  });

  it("a_hidden_label_still_names_the_box", async () => {
    const { container } = render(Checkbox, { label: "Milk", hideLabel: true });
    const box = screen.getByRole<HTMLInputElement>("checkbox", {
      name: "Milk",
    });
    await userEvent.setup().click(box);
    // The words stand beside the box already.
    expect(screen.queryByText("Milk")).toBeNull();
    expect(box.checked).toBe(true);
    expect(await axeViolations(container)).toEqual([]);
  });
});
