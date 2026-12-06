import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { RadioGroup } from "../src/index.ts";
import { axeViolations } from "./axe.ts";

const options = [
  { value: "light", label: "Day" },
  { value: "dark", label: "Evening", description: "Warm dark brown" },
  { value: "system", label: "Follow the system", disabled: true },
];

describe("RadioGroup", () => {
  it("keyboard_and_roles", async () => {
    const user = userEvent.setup();
    const onchange = vi.fn();
    render(RadioGroup, { legend: "Theme", options, value: "light", onchange });
    const group = screen.getByRole("radiogroup", { name: "Theme" });
    const day = screen.getByRole<HTMLInputElement>("radio", { name: "Day" });
    expect(group.contains(day)).toBe(true);
    expect(day.checked).toBe(true);

    await user.tab();
    expect(document.activeElement).toBe(day);
    await user.keyboard("{ArrowDown}");
    const evening = screen.getByRole<HTMLInputElement>("radio", {
      name: "Evening",
    });
    expect(evening.checked).toBe(true);
    expect(document.activeElement).toBe(evening);
    expect(onchange).toHaveBeenLastCalledWith("dark");
    expect(evening.getAttribute("aria-describedby")).toBe(
      screen.getByText("Warm dark brown").id,
    );
    expect(
      screen.getByRole("radio", { name: "Follow the system" }),
    ).toHaveProperty("disabled", true);
  });

  it("axe_clean", async () => {
    const { container } = render(RadioGroup, {
      legend: "Theme",
      options,
      value: "dark",
    });
    expect(await axeViolations(container)).toEqual([]);
  });
});
