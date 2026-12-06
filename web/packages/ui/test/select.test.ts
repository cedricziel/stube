import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { Select } from "../src/index.ts";
import { axeViolations } from "./axe.ts";

const options = [
  { value: "light", label: "Day" },
  { value: "dark", label: "Evening" },
  { value: "system", label: "Follow the system" },
];

describe("Select", () => {
  it("hidden_label_still_names_the_combobox", () => {
    render(Select, { label: "Theme", hideLabel: true, options });
    const label = screen.getByText("Theme");
    expect(label.classList).toContain("hidden");
    expect(screen.getByRole("combobox", { name: "Theme" })).toBeTruthy();
  });

  it("keyboard_and_roles", async () => {
    const user = userEvent.setup();
    const onchange = vi.fn();
    render(Select, { label: "Theme", options, value: "light", onchange });
    const combobox = screen.getByRole("combobox", { name: "Theme" });
    expect(combobox.textContent).toContain("Day");
    expect(combobox.getAttribute("aria-expanded")).toBe("false");

    await user.tab();
    await user.keyboard("{ArrowDown}");
    expect(combobox.getAttribute("aria-expanded")).toBe("true");
    const listbox = screen.getByRole("listbox", { name: "Theme" });
    const active = () =>
      document.getElementById(
        combobox.getAttribute("aria-activedescendant") ?? "",
      );
    expect(active()?.textContent).toBe("Day");
    expect(active()?.getAttribute("aria-selected")).toBe("true");

    await user.keyboard("{ArrowDown}");
    expect(active()?.textContent).toBe("Evening");
    await user.keyboard("{Enter}");
    expect(onchange).toHaveBeenCalledWith("dark");
    expect(combobox.getAttribute("aria-expanded")).toBe("false");
    expect(listbox.isConnected).toBe(false);
    expect(document.activeElement).toBe(combobox);
    expect(combobox.textContent).toContain("Evening");

    await user.keyboard(" ");
    await user.keyboard("{End}");
    expect(active()?.textContent).toBe("Follow the system");
    await user.keyboard("{Escape}");
    expect(combobox.getAttribute("aria-expanded")).toBe("false");
    expect(onchange).toHaveBeenCalledTimes(1);

    await user.keyboard("d");
    expect(combobox.getAttribute("aria-expanded")).toBe("true");
    expect(active()?.textContent).toBe("Day");
    await user.keyboard("{Enter}");
    expect(onchange).toHaveBeenLastCalledWith("light");
  });

  it("click_selects_option", async () => {
    const user = userEvent.setup();
    render(Select, { label: "Theme", options, value: "light" });
    await user.click(screen.getByRole("combobox"));
    await user.click(screen.getByRole("option", { name: "Follow the system" }));
    expect(screen.getByRole("combobox").textContent).toContain(
      "Follow the system",
    );
  });

  it("only_primary_click_selects", async () => {
    const user = userEvent.setup();
    const onchange = vi.fn();
    render(Select, { label: "Theme", options, value: "light", onchange });
    await user.click(screen.getByRole("combobox"));
    await user.pointer({
      keys: "[MouseRight]",
      target: screen.getByRole("option", { name: "Evening" }),
    });
    expect(onchange).not.toHaveBeenCalled();
    expect(screen.getByRole("listbox")).toBeTruthy();
  });

  it("type_ahead_matches_spaces", async () => {
    const user = userEvent.setup();
    const onchange = vi.fn();
    render(Select, {
      label: "City",
      options: [
        { value: "ny", label: "New York" },
        { value: "nd", label: "New Delhi" },
      ],
      onchange,
    });
    await user.tab();
    await user.keyboard("new d");
    expect(onchange).not.toHaveBeenCalled();
    await user.keyboard("{Enter}");
    expect(onchange).toHaveBeenCalledWith("nd");
  });

  it("axe_clean", async () => {
    const user = userEvent.setup();
    const { container } = render(Select, {
      label: "Theme",
      options,
      value: "dark",
    });
    expect(await axeViolations(container)).toEqual([]);
    await user.click(screen.getByRole("combobox"));
    expect(await axeViolations(container)).toEqual([]);
  });
});
